//! A classroom is an optional room feature, never an extra participant.
//! Only this server reconstructs the room. The coach accepts one seat's
//! ordinary observations, including at the end of a round.
use super::*;
use std::sync::Mutex as CacheLock;

mod recap;
pub(super) use recap::{recap, recap_book};

static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Playback {
    Auto,
    Paused,
    Step,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Classroom {
    pub playback: Playback,
    version: Version,
    // Keep only an initial deal and the actions, not a copy of every
    // intermediate hand distribution. Never serialized by the view API.
    initial: Option<Game>,
    pub(super) actions: Vec<(usize, Action)>,
    #[serde(skip)]
    cache: Arc<CacheLock<HashMap<usize, Progress>>>,
}

struct Progress {
    agent: Agent,
    clues: magician_ai::lesson::Notebook,
    page: Value,
}

impl Progress {
    // A spectator studies the acting bot's estimates, but never gets a
    // literal copy of its last private owl face in a retrospective. Keep
    // hypothetical branches intact and do not edit the cached seat view.
    fn display(&self, spectator: bool) -> Value {
        let mut page = self.page.clone();
        if spectator && let Some(analysis) = page.get_mut("analysis").and_then(Value::as_object_mut)
        {
            for key in ["repeat", "revisit"] {
                if analysis
                    .get(key)
                    .and_then(|v| v["secret"].as_u64())
                    .is_some_and(|s| s > 0)
                {
                    analysis.remove(key);
                }
            }
        }
        page
    }
}

impl Classroom {
    pub fn new(players: usize, demonstration: bool) -> Self {
        Self {
            playback: if demonstration {
                Playback::Paused
            } else {
                Playback::Auto
            },
            version: Version::difficulty("expert").for_players(players),
            initial: None,
            actions: vec![],
            cache: Default::default(),
        }
    }

    pub fn record(&mut self, g: &Game) -> Result<(), ApiError> {
        if self.initial.is_none() {
            if g.sequence != 0 {
                return Err(bad("练习记录缺少初始局面"));
            }
            let mut initial = g.clone();
            initial.events.clear();
            initial.record_events = false;
            self.initial = Some(initial);
        }
        if g.sequence == self.actions.len() as u64 {
            return Ok(());
        }
        replay::append(&mut self.actions, g)?;
        if self.playback == Playback::Step {
            self.playback = Playback::Paused;
        }
        Ok(())
    }

    /// Called only after the replay has reached a verified terminal state.
    pub(super) fn from_replay(mut initial: Game, actions: Vec<(usize, Action)>) -> Self {
        let mut book = Self::new(initial.players.len(), false);
        initial.events.clear();
        initial.record_events = false;
        book.initial = Some(initial);
        book.actions = actions;
        book
    }

    fn page(&self, seat: usize, spectator: bool) -> Result<Value, String> {
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| "Classroom cache unavailable")?;
        let end = self.actions.len() as u64;
        let old = cache.get(&seat);
        let seen = old
            .and_then(|r| r.agent.belief.as_ref())
            .map(|b| b.sequence);
        if let Some(item) = old.filter(|_| seen == Some(end)) {
            return Ok(item.display(spectator));
        }
        // Two requests may be delivered out of order. A stale request may
        // not consume a later observation or replace the more recent cache.
        let stale = seen.is_some_and(|seq| seq > end);
        let (progress, _) = self.calculate(seat, old.filter(|_| !stale))?;
        let page = progress.display(spectator);
        if !stale {
            cache.insert(seat, progress);
        }
        Ok(page)
    }

    fn calculate(
        &self,
        seat: usize,
        old: Option<&Progress>,
    ) -> Result<(Progress, Observation), String> {
        let mut agent = match old {
            Some(item) => item.agent.clone(),
            _ => Agent::new(self.version, 0, self.version.default_budget()),
        };
        let mut clues = old.map(|item| item.clues.clone()).unwrap_or_default();
        let mut game = self.initial.clone().ok_or("No initial deal")?;
        if agent.belief.is_none() {
            agent.observe_lesson(&game.observe(Some(seat)), &mut clues)?;
        }
        for (player, action) in &self.actions {
            game.step(*player, action.clone())?;
            if agent
                .belief
                .as_ref()
                .is_none_or(|b| b.sequence < game.sequence)
            {
                agent.observe_lesson(&game.observe(Some(seat)), &mut clues)?;
            }
        }
        let view = game.observe(Some(seat));
        let lesson = agent.lesson_with_notes(&view, &mut clues)?;
        let page = json!(lesson);
        Ok((Progress { agent, clues, page }, view))
    }
}

/// One-based action numbers. Choosing a face-down secret and starting a
/// new round are deliberately not treated as strategic decisions.
fn decisions(book: &Classroom, seat: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
    book.actions
        .iter()
        .enumerate()
        .filter_map(move |(number, (i, a))| {
            (*i == seat && matches!(a, Action::Cast { .. } | Action::Stop)).then_some(number + 1)
        })
}

pub(super) fn previous(room: &Room, seat: Option<usize>) -> Option<usize> {
    let seat = seat?;
    if room.seats[seat].kind != "human" {
        return None;
    }
    decisions(room.classroom.as_ref()?, seat).next_back()
}

/// With a human at the table, only that person can see the lesson and
/// only from their own seat. No query parameter can select an opponent.
pub(super) fn focus(room: &Room, host: bool, seat: Option<usize>) -> Option<usize> {
    room.classroom.as_ref()?;
    if let Some(i) = seat {
        return (room.seats[i].kind == "human").then_some(i);
    }
    if host && room.seats.iter().all(|s| s.kind == "ai") {
        return room.game.as_ref().map(|g| g.turn);
    }
    None
}

pub(super) async fn lesson(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    let (revision, seat, spectator, book) = {
        let store = shared.lock().await;
        let room = find(&store, &code)?;
        let (host, seat) = identity(room, &headers)?;
        let i = focus(room, host, seat)
            .ok_or_else(|| ApiError(StatusCode::FORBIDDEN, "该席位没有可用的课堂提示".into()))?;
        if !room
            .game
            .as_ref()
            .is_some_and(|g| matches!(g.phase, Phase::Playing | Phase::ChooseSecret))
        {
            return Err(bad("请在本轮进行中查看提示"));
        }
        (
            room.revision,
            i,
            seat.is_none(),
            room.classroom.clone().unwrap(),
        )
    };
    let permit = LIMIT.acquire().await.map_err(|_| bad("导师暂时离席"))?;
    let page = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        book.page(seat, spectator)
    })
    .await
    .map_err(|_| bad("暂时无法读取导师笔记"))?
    .map_err(|e| {
        eprintln!("Classroom inference failed: {e}");
        bad("本次推演未完成")
    })?;
    Ok(Json(json!({"revision": revision, "lesson":page})))
}

fn student(room: &Room, headers: &HeaderMap) -> Result<usize, ApiError> {
    let (_, seat) = identity(room, headers)?;
    seat.filter(|&i| room.seats[i].kind == "human" && room.classroom.is_some())
        .ok_or_else(|| ApiError(StatusCode::FORBIDDEN, "只有练习桌上的真人可以复盘".into()))
}

/// A deliberately opt-in export for reproducing an odd decision locally.
/// The payload is exactly the input to the offline lesson_view example.
/// All previous views omit redundant display logs, including at round end.
/// The last view is BEFORE this student's move, even if already played.
pub(super) async fn observations(
    State(shared): State<Shared>,
    Path((code, raw)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Vec<Observation>> {
    let (seat, mut game, actions) = {
        let store = shared.lock().await;
        let room = find(&store, &code)?;
        let seat = student(room, &headers)?;
        let book = room.classroom.as_ref().unwrap();
        let number = raw
            .parse::<usize>()
            .ok()
            .filter(|&n| {
                (n == book.actions.len() + 1
                    && room
                        .game
                        .as_ref()
                        .is_some_and(|g| g.turn == seat && g.phase == Phase::Playing))
                    || decisions(book, seat).any(|k| k == n)
            })
            .ok_or_else(|| bad("请选自己的出招"))?;
        let game = book.initial.clone().ok_or_else(|| bad("找不到练习记录"))?;
        (seat, game, book.actions[..number - 1].to_vec())
    };
    let permit = LIMIT.acquire().await.map_err(|_| bad("导师暂时离席"))?;
    let views = tokio::task::spawn_blocking(move || -> Result<Vec<Observation>, String> {
        let _permit = permit;
        game.record_events = true;
        let mut views = Vec::with_capacity(actions.len() + 1);
        for (player, action) in actions {
            let mut past = game.observe(Some(seat));
            past.events.clear();
            views.push(past);
            game.step(player, action)?;
        }
        if game.turn != seat || game.phase != Phase::Playing {
            return Err("No active decision".into());
        }
        let mut end = game.observe(Some(seat));
        end.events
            .retain(|e| e.round == end.round && e.kind != "round_start");
        views.push(end);
        Ok(views)
    })
    .await
    .map_err(|_| bad("暂时无法整理这局练习"))?
    .map_err(|_| bad("练习记录不完整"))?;
    Ok(Json(views))
}

/// Without a number this is always the latest decision. Query strings
/// never select a seat, observation or action.
pub(super) async fn review(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    review_at(shared, code, headers, None).await
}

pub(super) async fn decision(
    State(shared): State<Shared>,
    Path((code, number)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    review_at(shared, code, headers, Some(number)).await
}

/// Recreate the observation *before* a decision of the authenticated human.
/// The list contains only that human's own cast/stop numbers. Reject other
/// seats, nondecisions and out-of-range numbers identically. A separate
/// truncated replay must never consume the live coach cache.
async fn review_at(
    shared: Shared,
    code: String,
    headers: HeaderMap,
    requested: Option<String>,
) -> ApiResult<Value> {
    let (revision, seat, book) = {
        let store = shared.lock().await;
        let room = find(&store, &code)?;
        let seat = student(room, &headers)?;
        (room.revision, seat, room.classroom.clone().unwrap())
    };
    let number = requested
        .map(|s| {
            s.parse::<usize>()
                .map_err(|_| bad("这一手不在你的复盘记录里"))
        })
        .transpose()?;
    review_book(revision, seat, book, number).await
}

pub(super) async fn review_book(
    revision: u64,
    seat: usize,
    mut book: Classroom,
    requested: Option<usize>,
) -> ApiResult<Value> {
    let numbers: Vec<_> = decisions(&book, seat).collect();
    let number = match requested {
        Some(n) if numbers.binary_search(&n).is_ok() => n,
        Some(_) => return Err(bad("这一手不在你的复盘记录里")),
        None => *numbers.last().ok_or_else(|| bad("还没有可以复盘的出招"))?,
    };
    let action = book.actions[number - 1].1.clone();
    book.actions.truncate(number - 1);
    book.cache = Default::default();
    // A private copy adds the current round's public trail, never the answer.
    if let Some(initial) = book.initial.as_mut() {
        initial.record_events = true;
    }
    let permit = LIMIT.acquire().await.map_err(|_| bad("导师暂时离席"))?;
    let (progress, mut game) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        book.calculate(seat, None)
    })
    .await
    .map_err(|_| bad("暂时无法读取导师笔记"))?
    .map_err(|e| {
        eprintln!("Classroom review failed: {e}");
        bad("暂时无法复盘这一手")
    })?;
    let mut trail = std::mem::take(&mut game.events);
    trail.retain(|e| e.round == game.round && e.kind != "round_start");
    Ok(Json(json!({
        "revision": revision, "game": game, "lesson": progress.page, "action": action,
        "decisions":numbers, "trail":trail
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Control {
    revision: u64,
    playback: Playback,
}

pub(super) async fn playback(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Control>,
) -> ApiResult<Value> {
    let mut store = shared.lock().await;
    let mut room = find(&store, &code)?.clone();
    let (host, seat) = identity(&room, &headers)?;
    if !host {
        return Err(ApiError(StatusCode::FORBIDDEN, "仅房主能控制演示".into()));
    }
    check_revision(&room, req.revision)?;
    let g = room
        .game
        .as_ref()
        .filter(|g| g.phase != Phase::Finished)
        .ok_or_else(|| bad("对局未进行"))?;
    let study = room
        .classroom
        .as_ref()
        .ok_or_else(|| bad("当前并非学习模式"))?;
    if req.playback == Playback::Step {
        let bot_turn = if g.phase == Phase::RoundEnd {
            all_builtin_ai(&room)
        } else {
            let s = &room.seats[g.turn];
            s.kind == "ai" && s.driver == Driver::Builtin
        };
        if !bot_turn || study.playback != Playback::Paused {
            return Err(bad("请在暂停时单步演示内置 AI 的行动"));
        }
    }
    room.classroom.as_mut().unwrap().playback = req.playback;
    room.revision += 1;
    save(&mut store, room).await?;
    if req.playback == Playback::Step {
        store.next_ai.remove(&code.to_uppercase());
    }
    Ok(Json(view(find(&store, &code)?, host, seat)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectator_does_not_receive_private_owl_face_even_from_cache() {
        let mut g = (1..100)
            .map(|seed| Game::new(3, seed, 0).unwrap())
            .find(|g| g.players[0].hand[4] > 0)
            .unwrap();
        let mut book = Classroom::new(3, true);
        assert!(book.record(&g).is_ok());
        for action in [Action::Cast { spell: 4 }, Action::TakeSecret { index: 0 }] {
            g.step(0, action).unwrap();
            assert!(book.record(&g).is_ok());
        }
        let public = book.page(0, true).unwrap();
        let participant = book.page(0, false).unwrap();
        assert_eq!(public["action"], participant["action"]);
        assert_eq!(public["probabilities"], participant["probabilities"]);
        assert_eq!(
            participant["analysis"]["repeat"]["secret"],
            g.observe(Some(0)).players[0].secrets.as_ref().unwrap()[0]
        );
        for key in ["repeat", "revisit"] {
            assert!(public["analysis"].get(key).is_none());
        }
        assert_eq!(public, book.page(0, true).unwrap());
        assert_eq!(participant, book.page(0, false).unwrap());
    }
}
