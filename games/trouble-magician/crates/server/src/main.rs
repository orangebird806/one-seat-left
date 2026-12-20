use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use magician_ai::neural::Network;
use magician_ai::{Agent, Version};
static EXPERT_NETWORK: std::sync::OnceLock<HashMap<usize, Network>> = std::sync::OnceLock::new();
use magician_engine::{Action, Game, Observation, Phase};
use rand::{Rng, distr::Alphanumeric};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;
use tower_http::services::ServeDir;
mod classroom;
mod replay;
use classroom::{Classroom, Playback};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
    Expert,
}
impl Difficulty {
    fn id(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
            Self::Expert => "expert",
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Driver {
    #[default]
    External,
    Builtin,
}
#[derive(Clone, Serialize, Deserialize)]
struct Seat {
    #[serde(default)]
    network: Option<Network>,
    name: String,
    kind: String,
    token: Option<String>,
    ready: bool,
    #[serde(default)]
    difficulty: Option<Difficulty>,
    #[serde(default)]
    driver: Driver,
    #[serde(default)]
    agent: Option<Agent>,
    // Queue the expert's own views so inference happens outside the store lock.
    // Persisting the queue lets an interrupted turn resume without losing clues.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<Observation>,
}

impl Seat {
    fn new_agent(&self, n: usize) -> Agent {
        let seed = rand::random();
        if self.network.is_some() {
            magician_ai::neural::base_agent(seed)
        } else {
            Agent::for_players(self.difficulty.unwrap_or_default().id(), n, seed)
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Room {
    code: String,
    name: String,
    host: String,
    seats: Vec<Seat>,
    game: Option<Game>,
    revision: u64,
    created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    classroom: Option<Classroom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recording: Option<replay::Recording>,
}
struct Store {
    rooms: HashMap<String, Room>,
    path: PathBuf,
    running: HashSet<String>,
    next_ai: HashMap<String, std::time::Instant>,
}
type Shared = Arc<Mutex<Store>>;
struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
type ApiResult<T> = Result<Json<T>, ApiError>;
async fn no_cache(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut response = next.run(request).await;
    if response.status().is_client_error()
        && !response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/json"))
    {
        response = ApiError(
            response.status(),
            "请求格式不正确，请检查字段、类型和请求方法".into(),
        )
        .into_response();
    }
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    response
}
fn bad(s: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, s.into())
}
fn token() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(40)
        .map(char::from)
        .collect()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn identity(room: &Room, headers: &HeaderMap) -> Result<(bool, Option<usize>), ApiError> {
    let t = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "缺少房间凭证".into()))?;
    let host = room.host == t;
    let seat = room
        .seats
        .iter()
        .position(|s| s.token.as_deref() == Some(t));
    if !host && seat.is_none() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "房间凭证无效".into()));
    }
    Ok((host, seat))
}
fn find<'a>(store: &'a Store, code: &str) -> Result<&'a Room, ApiError> {
    store
        .rooms
        .get(&code.to_uppercase())
        .ok_or(ApiError(StatusCode::NOT_FOUND, "房间不存在".into()))
}
fn update_agents(room: &mut Room) {
    let Some(game) = &room.game else {
        return;
    };
    // No further decisions are possible after the game ends. Skipping the
    // extra observation also keeps built-in agents on the normal player view.
    if game.phase == Phase::Finished {
        return;
    }
    for (i, seat) in room.seats.iter_mut().enumerate() {
        if seat.kind == "ai" && seat.driver == Driver::Builtin {
            if seat.agent.is_none() {
                seat.network = if seat.difficulty == Some(Difficulty::Expert) {
                    EXPERT_NETWORK
                        .get()
                        .and_then(|models| models.get(&game.players.len()))
                        .cloned()
                } else {
                    None
                };
                seat.agent = Some(seat.new_agent(game.players.len()));
            }
            let agent = seat.agent.as_mut().unwrap();
            if agent.version == Version::Expert4 {
                let last = seat
                    .pending
                    .last()
                    .map(|v| v.sequence)
                    .or_else(|| agent.belief.as_ref().map(|b| b.sequence));
                if last != Some(game.sequence) {
                    let mut view = game.observe(Some(i));
                    view.events = vec![];
                    seat.pending.push(view);
                }
            } else if let Err(e) = agent.observe(&game.observe(Some(i))) {
                eprintln!("AI observation error: {e}");
            }
        }
    }
}
async fn save(store: &mut Store, mut room: Room) -> Result<(), ApiError> {
    update_agents(&mut room);
    if let (Some(study), Some(g)) = (&mut room.classroom, &room.game) {
        study.record(g)?;
    } else if let (Some(log), Some(g)) = (&mut room.recording, &room.game) {
        replay::append(&mut log.actions, g)?;
    }
    let bytes = serde_json::to_vec(&room).map_err(|_| bad("无法编码房间"))?;
    let tmp = store.path.join(format!("{}.tmp", room.code));
    let path = store.path.join(format!("{}.json", room.code));
    tokio::fs::write(&tmp, bytes)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "无法保存房间".into()))?;
    tokio::fs::rename(&tmp, &path)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "无法保存房间".into()))?;
    // Leave time for all browsers to show an action, including a human's cast before an AI reply.
    if room.game.as_ref().is_some_and(|g| {
        store
            .rooms
            .get(&room.code)
            .and_then(|r| r.game.as_ref())
            .is_none_or(|old| old.sequence != g.sequence)
    }) {
        let pause = if room
            .game
            .as_ref()
            .is_some_and(|g| g.phase == Phase::RoundEnd)
        {
            4500
        } else {
            2600
        };
        store.next_ai.insert(
            room.code.clone(),
            std::time::Instant::now() + std::time::Duration::from_millis(pause),
        );
    }
    store.rooms.insert(room.code.clone(), room);
    Ok(())
}
fn all_builtin_ai(room: &Room) -> bool {
    !room.seats.is_empty()
        && room
            .seats
            .iter()
            .all(|s| s.kind == "ai" && s.driver == Driver::Builtin)
}
fn view(room: &Room, host: bool, seat: Option<usize>) -> Value {
    let game = room.game.as_ref().map(|g| {
        if seat.is_none() && all_builtin_ai(room) {
            // An all-built-in-AI exhibition has no human seat whose private
            // information could leak, so let the spectator see every hand.
            g.observe_all_hands()
        } else if let Some(index) = seat {
            if matches!(g.phase, Phase::RoundEnd | Phase::Finished)
                && room.seats[index].kind == "human"
            {
                // Round-end and post-game reveal for the human player only. AI
                // seats keep the normal view so external clients never receive
                // their own hidden hand.
                g.observe_with_own_hand(index)
            } else {
                g.observe(seat)
            }
        } else {
            g.observe(seat)
        }
    });
    json!({"code":room.code,"name":room.name,"revision":room.revision,"is_host":host,"seat":seat,
        "learning":room.classroom.is_some(),
        "playback":room.classroom.as_ref().map(|study|study.playback),
        "lesson_seat":classroom::focus(room,host,seat),
        "review_sequence":classroom::previous(room,seat),
        "replay_available":replay::available(room,host,seat),
        "seats":room.seats.iter().map(|s|json!({"name":s.name,"kind":s.kind,"occupied":s.token.is_some(),"ready":s.ready,"difficulty":s.difficulty,"driver":s.driver,"ai_version":s.network.as_ref().map(|n|format!("residual-nn-v1/{}",n.id)).or_else(||s.agent.as_ref().map(|a|a.version.id()))})).collect::<Vec<_>>(),"game":game})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    player_name: String,
    players: usize,
    ai_count: usize,
    participate: bool,
    #[serde(default)]
    ai_difficulties: Vec<Difficulty>,
    #[serde(default)]
    ai_driver: Driver,
    #[serde(default)]
    learning: bool,
}
async fn create(State(shared): State<Shared>, Json(req): Json<Create>) -> ApiResult<Value> {
    if !req.ai_difficulties.is_empty() && req.ai_difficulties.len() != req.ai_count {
        return Err(bad("每个 AI 席位需指定一个难度"));
    }
    if !(2..=5).contains(&req.players)
        || req.ai_count > req.players
        || req.ai_count + usize::from(req.participate) > req.players
    {
        return Err(bad("请检查人数和 AI 席位数"));
    }
    if req.learning && req.players - req.ai_count > 1 {
        return Err(bad("学习模式最多允许一名真人参赛，请增加 AI 席位"));
    }
    if req.name.trim().is_empty()
        || req.name.chars().count() > 32
        || req.player_name.trim().is_empty()
        || req.player_name.chars().count() > 20
    {
        return Err(bad("房间名限 1～32 字，昵称限 1～20 字"));
    }
    let mut store = shared.lock().await;
    let expired: Vec<String> = store
        .rooms
        .values()
        .filter(|r| now().saturating_sub(r.created) > 30 * 86400)
        .map(|r| r.code.clone())
        .collect();
    for code in expired {
        store.rooms.remove(&code);
        let _ = tokio::fs::remove_file(store.path.join(format!("{code}.json"))).await;
    }
    if store.rooms.len() >= 1000 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "房间数量已满".into(),
        ));
    }
    let code = loop {
        let c: String = rand::rng()
            .sample_iter(Alphanumeric)
            .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            .take(6)
            .map(char::from)
            .collect();
        if !store.rooms.contains_key(&c) {
            break c;
        }
    };
    let host = token();
    let mut seats = Vec::new();
    if req.participate {
        seats.push(Seat {
            name: req.player_name.trim().into(),
            kind: "human".into(),
            token: Some(host.clone()),
            ready: true,
            difficulty: None,
            driver: Driver::External,
            agent: None,
            pending: vec![],
            network: None,
        });
    }
    for i in 0..req.ai_count {
        seats.push(Seat {
            name: format!(
                "{} {}",
                if req.ai_driver == Driver::Builtin {
                    "星塔魔法师"
                } else {
                    "AI 接口"
                },
                i + 1
            ),
            kind: "ai".into(),
            token: Some(token()),
            ready: req.ai_driver == Driver::Builtin,
            difficulty: Some(req.ai_difficulties.get(i).copied().unwrap_or_default()),
            driver: req.ai_driver,
            agent: None,
            pending: vec![],
            network: None,
        });
    }
    while seats.len() < req.players {
        seats.push(Seat {
            name: "等待魔法师".into(),
            kind: "human".into(),
            token: None,
            ready: false,
            difficulty: None,
            driver: Driver::External,
            agent: None,
            pending: vec![],
            network: None,
        });
    }
    let room = Room {
        code: code.clone(),
        name: req.name.trim().into(),
        host: host.clone(),
        seats,
        game: None,
        revision: 0,
        created: now(),
        recording: None,
        classroom: req.learning.then(|| {
            Classroom::new(
                req.players,
                req.players == req.ai_count && req.ai_driver == Driver::Builtin,
            )
        }),
    };
    save(&mut store, room).await?;
    Ok(Json(json!({"code":code,"token":host})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    name: String,
}
async fn join(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    Json(req): Json<Join>,
) -> ApiResult<Value> {
    if req.name.trim().is_empty() || req.name.chars().count() > 20 {
        return Err(bad("昵称限 1～20 字"));
    }
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    if room.game.is_some() {
        return Err(bad("游戏已经开始"));
    }
    let seat = room
        .seats
        .iter_mut()
        .find(|s| s.kind == "human" && s.token.is_none())
        .ok_or(bad("房间已满"))?;
    let t = token();
    seat.name = req.name.trim().into();
    seat.token = Some(t.clone());
    seat.ready = true;
    room.revision += 1;
    save(&mut store, room).await?;
    Ok(Json(json!({"code":code.to_uppercase(),"token":t})))
}
async fn state(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    let store = shared.lock().await;
    let room = find(&store, &code)?;
    let (host, seat) = identity(room, &headers)?;
    Ok(Json(view(room, host, seat)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ready {
    difficulty: Option<Difficulty>,
}
async fn ready(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Ready>,
) -> ApiResult<Value> {
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    let (_, seat) = identity(&room, &headers)?;
    let seat = seat.ok_or(bad("旁观房主没有参赛席位"))?;
    if room.game.is_some() {
        return Err(bad("游戏已经开始"));
    }
    if room.seats[seat].kind == "ai"
        && req.difficulty != Some(room.seats[seat].difficulty.unwrap_or_default())
    {
        return Err(bad("客户端必须明确确认能提供该席位所选难度"));
    }
    room.seats[seat].ready = true;
    room.revision += 1;
    save(&mut store, room).await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    revision: u64,
    first: usize,
}
async fn start(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Start>,
) -> ApiResult<Value> {
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    let (host, seat) = identity(&room, &headers)?;
    if !host {
        return Err(ApiError(StatusCode::FORBIDDEN, "只有房主能开始游戏".into()));
    }
    check_revision(&room, req.revision)?;
    if room.game.is_some() {
        return Err(bad("游戏已经开始"));
    }
    if room.seats.iter().any(|s| s.token.is_none() || !s.ready) {
        return Err(bad("请等待真人加入，并连接所有 AI 接口"));
    }
    let seed = rand::random();
    room.game = Some(Game::new(room.seats.len(), seed, req.first).map_err(|e| bad(&e))?);
    room.recording = Some(replay::Recording::new(seed, req.first));
    room.revision += 1;
    save(&mut store, room).await?;
    // The initial response already includes the concrete, pinned bot versions.
    Ok(Json(view(find(&store, &code)?, host, seat)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    revision: u64,
    action: Action,
}
fn check_revision(room: &Room, revision: u64) -> Result<(), ApiError> {
    if room.revision != revision {
        Err(ApiError(
            StatusCode::CONFLICT,
            "桌面已更新，请刷新后重试".into(),
        ))
    } else {
        Ok(())
    }
}
async fn action(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Move>,
) -> ApiResult<Value> {
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    let (host, seat) = identity(&room, &headers)?;
    check_revision(&room, req.revision)?;
    let game = room.game.as_mut().ok_or(bad("游戏尚未开始"))?;
    if host && seat.is_none() && req.action == Action::NextRound && game.phase == Phase::RoundEnd {
        game.step(game.turn, req.action).map_err(|e| bad(&e))?;
    } else {
        game.step(seat.ok_or(bad("旁观者不能替参赛者行动"))?, req.action)
            .map_err(|e| bad(&e))?;
    }
    room.revision += 1;
    save(&mut store, room).await?;
    // The classroom log (including the latest reviewable decision) is
    // updated on save. Return exactly the view a subsequent GET will see.
    Ok(Json(view(find(&store, &code)?, host, seat)))
}
async fn agents(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    let store = shared.lock().await;
    let room = find(&store, &code)?;
    let (host, _) = identity(room, &headers)?;
    if !host {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "只有房主能获取 AI 接口凭证".into(),
        ));
    }
    Ok(Json(json!({"agents":room.seats.iter().enumerate()
            // A student must not be able to use the host interface to
            // obtain another view of their own face-down hand. Built-ins
            // in a practice room never need external control credentials.
            .filter(|(_,s)|s.kind=="ai" && (room.classroom.is_none() || s.driver==Driver::External))
            .map(|(i,s)|json!({"seat":i,"name":s.name,"token":s.token,"difficulty":s.difficulty})).collect::<Vec<_>>()})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigureAgent {
    revision: u64,
    seat: usize,
    difficulty: Difficulty,
}
async fn configure_agent(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<ConfigureAgent>,
) -> ApiResult<Value> {
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    let (host, seat) = identity(&room, &headers)?;
    if !host {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "只有房主能调整 AI 难度".into(),
        ));
    }
    check_revision(&room, req.revision)?;
    if room.game.is_some() {
        return Err(bad("请在开局前调整 AI 难度"));
    }
    let target = room
        .seats
        .get_mut(req.seat)
        .filter(|s| s.kind == "ai")
        .ok_or(bad("该座位不是 AI 席位"))?;
    target.difficulty = Some(req.difficulty);
    target.ready = target.driver == Driver::Builtin;
    target.agent = None;
    target.pending.clear();
    target.network = None;
    room.revision += 1;
    let v = view(&room, host, seat);
    save(&mut store, room).await?;
    Ok(Json(v))
}
/// Policies run in bounded background workers, outside the room mutex. Jobs use ONLY observations.
async fn ai_loop(shared: Shared) {
    let permits = Arc::new(tokio::sync::Semaphore::new(2));
    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(150));
    loop {
        ticker.tick().await;
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            continue;
        };
        let job = {
            let mut store = shared.lock().await;
            let now = std::time::Instant::now();
            let selected = store.rooms.values().find_map(|r| {
                if store.running.contains(&r.code)
                    || store.next_ai.get(&r.code).is_some_and(|t| *t > now)
                    || r.classroom
                        .as_ref()
                        .is_some_and(|s| s.playback == Playback::Paused)
                {
                    return None;
                }
                let g = r.game.as_ref()?;
                if g.phase == Phase::Finished {
                    return None;
                }
                let actor = if g.phase == Phase::RoundEnd {
                    if r.seats.iter().any(|s| s.kind != "ai") {
                        return None;
                    }
                    r.seats.iter().position(|s| s.driver == Driver::Builtin)?
                } else {
                    g.turn
                };
                let seat = &r.seats[actor];
                if seat.kind != "ai" || seat.driver != Driver::Builtin {
                    return None;
                }
                let agent = seat
                    .agent
                    .clone()
                    .unwrap_or_else(|| seat.new_agent(g.players.len()));
                Some((
                    r.code.clone(),
                    r.revision,
                    actor,
                    g.observe(Some(actor)),
                    agent,
                    seat.network.clone(),
                    seat.pending.clone(),
                ))
            });
            if let Some((code, ..)) = &selected {
                store.running.insert(code.clone());
            }
            selected
        };
        let Some((code, revision, actor, observation, mut agent, network, pending)) = job else {
            continue;
        };
        let shared = shared.clone();
        tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                for view in &pending {
                    if let Err(error) = agent.observe(view) {
                        return (agent, Err(error));
                    }
                }
                let decision = if let Some(network) = network {
                    magician_ai::neural::decide(&mut agent, &network, &observation)
                } else {
                    agent.decide(&observation)
                };
                (agent, decision)
            })
            .await;
            let mut store = shared.lock().await;
            store.running.remove(&code);
            store.next_ai.insert(
                code.clone(),
                std::time::Instant::now() + std::time::Duration::from_millis(2600),
            );
            if let Ok((agent, Ok(decision))) = result {
                if let Some(mut room) = store
                    .rooms
                    .get(&code)
                    .filter(|r| r.revision == revision)
                    .cloned()
                    && let Some(g) = &mut room.game
                    && g.step(actor, decision.action).is_ok()
                {
                    room.seats[actor].agent = Some(agent);
                    room.seats[actor].pending.clear();
                    room.revision += 1;
                    if save(&mut store, room).await.is_err() {
                        eprintln!("AI move could not be saved");
                    }
                }
            } else {
                eprintln!("AI worker failed; will retry on next tick");
            }
            drop(permit);
        });
    }
}
#[tokio::main]
async fn main() {
    // Only explicit residual-network overrides use the frozen round 3 teacher.
    let mut networks = HashMap::new();
    if let Ok(path) = std::env::var("EXPERT_MODEL") {
        let model = Network::load(&path).expect("valid EXPERT_MODEL checkpoint");
        for n in 2..=5 {
            networks.insert(n, model.clone());
        }
    }
    for n in 2..=5 {
        if let Ok(path) = std::env::var(format!("EXPERT_MODEL_{n}")) {
            networks.insert(
                n,
                Network::load(&path).expect("valid per-player expert checkpoint"),
            );
        }
    }
    let _ = EXPERT_NETWORK.set(networks);
    let path = PathBuf::from(std::env::var("DATA_DIR").unwrap_or("data".into()));
    tokio::fs::create_dir_all(&path)
        .await
        .expect("create DATA_DIR");
    let mut rooms = HashMap::new();
    let mut entries = tokio::fs::read_dir(&path).await.unwrap();
    while let Some(entry) = entries.next_entry().await.unwrap() {
        if entry.path().extension().and_then(|s| s.to_str()) == Some("json") {
            match tokio::fs::read(entry.path())
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Room>(&b).ok())
            {
                Some(r) => {
                    rooms.insert(r.code.clone(), r);
                }
                None => eprintln!(
                    "Skipped unreadable room snapshot: {}",
                    entry.path().display()
                ),
            }
        }
    }
    let shared = Arc::new(Mutex::new(Store {
        rooms,
        path,
        running: HashSet::new(),
        next_ai: HashMap::new(),
    }));
    tokio::spawn(ai_loop(shared.clone()));
    let api = Router::new()
        .route(
            "/health",
            get(|| async {
                Json(json!({
                    "ok": true,
                    "ruleset": magician_engine::RULESET,
                    "version": env!("CARGO_PKG_VERSION")
                }))
            }),
        )
        .route("/rooms", post(create))
        .route("/rooms/{code}/join", post(join))
        .route("/rooms/{code}/state", get(state))
        .route("/rooms/{code}/replay", get(replay::export))
        .route(
            "/replays",
            post(replay::open).layer(axum::extract::DefaultBodyLimit::max(replay::MAX_BYTES)),
        )
        .route("/rooms/{code}/lesson", get(classroom::lesson))
        .route("/rooms/{code}/recap", get(classroom::recap))
        .route("/rooms/{code}/review", get(classroom::review))
        .route("/rooms/{code}/review/{number}", get(classroom::decision))
        .route(
            "/rooms/{code}/observations/{number}",
            get(classroom::observations),
        )
        .route("/rooms/{code}/playback", post(classroom::playback))
        .route("/rooms/{code}/ready", post(ready))
        .route("/rooms/{code}/start", post(start))
        .route("/rooms/{code}/actions", post(action))
        .route("/rooms/{code}/agents", get(agents))
        .route("/rooms/{code}/agents/config", post(configure_agent))
        .fallback(|| async { (StatusCode::NOT_FOUND, Json(json!({"error":"接口不存在"}))) })
        .with_state(shared)
        .layer(axum::middleware::from_fn(no_cache));
    let web = std::env::var("WEB_DIR").unwrap_or("web/dist".into());
    let app = Router::new()
        .nest("/api", api)
        .fallback_service(ServeDir::new(web))
        .layer(axum::extract::DefaultBodyLimit::max(8192));
    let addr = std::env::var("BIND_ADDR").unwrap_or("127.0.0.1:3000".into());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind server");
    println!("Magician is ready at http://{addr}");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_room(n: usize) -> Room {
        Room {
            name: "Session".into(),
            code: "DEMO".into(),
            host: "private".into(),
            revision: 1,
            created: 0,
            classroom: None,
            recording: None,
            game: Some(Game::new(n, 416, 1).unwrap()),
            seats: (0..n)
                .map(|i| Seat {
                    network: None,
                    name: format!("Bot {i}"),
                    kind: "ai".into(),
                    token: Some(format!("private-{i}")),
                    ready: true,
                    difficulty: Some(Difficulty::Expert),
                    driver: if i == 0 {
                        Driver::Builtin
                    } else {
                        Driver::External
                    },
                    agent: None,
                    pending: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn pending_observations_survive_restart_and_never_reach_spectators() {
        let mut room = example_room(4);
        let mut live = Agent::for_players("expert", 4, 573);
        room.seats[0].agent = Some(live.clone());
        let mut compared = 0;
        let mut max_pending = 0;
        for _ in 0..35 {
            update_agents(&mut room);
            update_agents(&mut room);
            let g = room.game.as_ref().unwrap();
            if g.phase == Phase::Finished {
                break;
            }
            let turn = g.turn;
            let o = g.observe(Some(0));
            live.observe(&o).unwrap();
            let queued = &room.seats[0].pending;
            max_pending = max_pending.max(queued.len());
            assert!(
                queued
                    .windows(2)
                    .all(|ab| ab[0].sequence + 1 == ab[1].sequence)
            );
            for obs in queued {
                assert_eq!(obs.viewer, Some(0));
                assert!(obs.players[0].hand.is_none() && obs.events.is_empty());
                assert!(obs.players[1..].iter().all(|p| p.secrets.is_none()));
            }
            let public = view(&room, true, None).to_string();
            for key in [
                "agent",
                "pending",
                "insight",
                "hypotheses",
                "weights",
                "by_hand",
                "private",
            ] {
                assert!(!public.contains(key));
            }
            // Simulate a fresh process on every move, even between two casts.
            room = serde_json::from_slice(&serde_json::to_vec(&room).unwrap()).unwrap();
            let action = if turn == 0 {
                let seat = &mut room.seats[0];
                let resumed = seat.agent.as_mut().unwrap();
                for obs in seat.pending.drain(..) {
                    resumed.observe(&obs).unwrap();
                }
                let a = resumed.decide(&o).unwrap().action;
                assert_eq!(live.decide(&o).unwrap().action, a);
                assert_eq!(
                    serde_json::to_vec(resumed).unwrap(),
                    serde_json::to_vec(&live).unwrap()
                );
                compared += 1;
                a
            } else {
                let g = room.game.as_ref().unwrap();
                let actions = g.legal_actions(turn);
                actions
                    .iter()
                    .find(|a| matches!(a, Action::Stop))
                    .unwrap_or_else(|| actions.last().unwrap())
                    .clone()
            };
            room.game.as_mut().unwrap().step(turn, action).unwrap();
        }
        assert!(compared > 2 && max_pending >= 4);
    }

    #[test]
    fn old_seat_with_a_pinned_network_uses_the_same_teacher_after_loading() {
        let mut r = example_room(2);
        r.seats[0].network = magician_ai::neural::promoted_network(2);
        r.seats[0].agent = Some(magician_ai::neural::base_agent(175));
        let bytes = serde_json::to_vec(&r).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("pending"));
        let mut r: Room = serde_json::from_slice(&bytes).unwrap();
        update_agents(&mut r);
        let seat = &r.seats[0];
        assert!(seat.pending.is_empty());
        assert_eq!(seat.agent.as_ref().unwrap().version, Version::Champion3);
        assert_eq!(seat.new_agent(2).version, Version::Champion3);
        assert_eq!(
            view(&r, true, None)["seats"][0]["ai_version"],
            "residual-nn-v1/nn-r3-mixwide-160"
        );
    }
}
