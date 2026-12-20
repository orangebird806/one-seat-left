//! Completed games only. A replay contains enough information to deal every
//! hand, so it is never part of a live room view. Import is stateless: the
//! client supplies the file instead of a room code or a player credential.
use super::*;
use magician_engine::RULESET;

const FORMAT: &str = "trouble-magician-replay-v1";
pub(super) const MAX_BYTES: usize = 256 * 1024;
// Each round has at most 32 playable stones and a bounded pool of HP.
// Even at two seats somebody scores every round and 8 ends the match.
const MAX_ACTIONS: usize = 2048;
type Steps = Vec<(usize, Action)>;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Recording {
    seed: u64,
    first: usize,
    // Learning rooms already persist these in Classroom. Never log twice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) actions: Steps,
}

impl Recording {
    pub(super) fn new(seed: u64, first: usize) -> Self {
        Self {
            seed,
            first,
            actions: vec![],
        }
    }
}

/// Record accepted transitions at the same commit point as the room snapshot.
/// Saving an unchanged room (e.g. pausing playback) must not add a step.
pub(super) fn append(actions: &mut Steps, game: &Game) -> Result<(), ApiError> {
    if game.sequence != actions.len() as u64 {
        let t = game
            .last_transition
            .as_ref()
            .filter(|t| t.sequence == game.sequence && t.sequence == actions.len() as u64 + 1)
            .ok_or_else(|| bad("对局记录不连续"))?;
        actions.push((t.player, t.action.clone()));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Participant {
    Human {},
    Ai {
        difficulty: Difficulty,
        driver: Driver,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replay {
    format: String,
    ruleset: String,
    // Decimal string, since a JS number cannot losslessly store every u64.
    seed: String,
    first: usize,
    focus: usize,
    seats: Vec<Participant>,
    actions: Steps,
    scores: Vec<u32>,
    winners: Vec<usize>,
    // Optional one-based picks for manually recovered archives. A choice at
    // such a position is a reconstruction, not an observed private stone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    uncertain_secrets: Vec<usize>,
}

fn may_export(room: &Room, host: bool, seat: Option<usize>) -> bool {
    host || seat.is_some_and(|i| room.seats[i].kind == "human")
}

fn recorded_actions(room: &Room) -> Option<&Steps> {
    let log = room.recording.as_ref()?;
    Some(room.classroom.as_ref().map_or(&log.actions, |b| &b.actions))
}

pub(super) fn available(room: &Room, host: bool, seat: Option<usize>) -> bool {
    may_export(room, host, seat)
        && room.game.as_ref().is_some_and(|game| {
            game.phase == Phase::Finished
                && recorded_actions(room)
                    .is_some_and(|actions| actions.len() as u64 == game.sequence)
        })
}

fn make_file(room: &Room, host: bool, seat: Option<usize>) -> Result<Replay, ApiError> {
    if !may_export(room, host, seat) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "仅房主和参赛玩家能导出回放".into(),
        ));
    }
    let game = room
        .game
        .as_ref()
        .filter(|g| g.phase == Phase::Finished)
        .ok_or_else(|| bad("整场对局结束后才能查看回放"))?;
    let log = room
        .recording
        .as_ref()
        .ok_or_else(|| bad("旧版房间未保存完整回放"))?;
    let actions = recorded_actions(room)
        .filter(|a| a.len() as u64 == game.sequence)
        .ok_or_else(|| bad("回放记录不完整"))?;
    let seats = room
        .seats
        .iter()
        .map(|s| {
            if s.kind == "human" {
                Participant::Human {}
            } else {
                Participant::Ai {
                    difficulty: s.difficulty.unwrap_or_default(),
                    driver: s.driver,
                }
            }
        })
        .collect();
    let focus = seat
        .or_else(|| room.seats.iter().position(|s| s.kind == "human"))
        .unwrap_or(log.first);
    Ok(Replay {
        format: FORMAT.into(),
        ruleset: RULESET.into(),
        seed: log.seed.to_string(),
        first: log.first,
        focus,
        seats,
        actions: actions.clone(),
        scores: game.players.iter().map(|p| p.score).collect(),
        winners: game.winners.clone(),
        uncertain_secrets: vec![],
    })
}

pub(super) async fn export(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    let (file, expected) = {
        let store = shared.lock().await;
        let room = find(&store, &code)?;
        let (host, seat) = identity(room, &headers)?;
        let file = make_file(room, host, seat)?;
        (file, room.game.clone().unwrap())
    };
    let (_, end) = file.validate(file.focus)?;
    if json!(end) != json!(expected) {
        return Err(bad("回放与原局不一致，无法导出"));
    }
    Ok(Json(json!(file)))
}

impl Replay {
    /// Never deserialize a client-supplied Game, belief or lesson. Play all
    /// actions under the standard rules, even when reviewing an early move.
    fn validate(&self, seat: usize) -> Result<(Game, Game), ApiError> {
        if self.format != FORMAT || self.ruleset != RULESET {
            return Err(bad("这份回放的格式或规则版本不受支持"));
        }
        let n = self.seats.len();
        if !(2..=5).contains(&n)
            || self.focus >= n
            || seat >= n
            || self.actions.is_empty()
            || self.actions.len() > MAX_ACTIONS
        {
            return Err(bad("回放的座位或手数不正确"));
        }
        let seed = self
            .seed
            .parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == self.seed)
            .ok_or_else(|| bad("回放的发牌记录不正确"))?;
        let initial = Game::new(n, seed, self.first).map_err(|e| bad(&e))?;
        let mut game = initial.clone();
        for (i, (actor, action)) in self.actions.iter().enumerate() {
            game.step(*actor, action.clone())
                .map_err(|_| bad(&format!("回放第 {} 手不符合规则", i + 1)))?;
        }
        if game.phase != Phase::Finished
            || self.winners != game.winners
            || !game
                .players
                .iter()
                .map(|p| p.score)
                .eq(self.scores.iter().copied())
        {
            return Err(bad("回放未到终局，或比分与记录不符"));
        }
        if !self.uncertain_secrets.windows(2).all(|p| p[0] < p[1])
            || self.uncertain_secrets.iter().any(|&k| {
                k == 0
                    || !matches!(
                        self.actions.get(k - 1),
                        Some((_, Action::TakeSecret { .. }))
                    )
            })
        {
            return Err(bad("回放的秘密石标记不正确"));
        }
        Ok((initial, game))
    }

    // One turn's events per frame keeps both the complete timeline and
    // response size linear. The optional reveal is separate from the POV.
    fn frames(&self, mut g: Game, seat: usize) -> Result<Value, ApiError> {
        let mut frames = Vec::with_capacity(self.actions.len() + 1);
        let mut hands = Vec::with_capacity(self.actions.len() + 1);
        for i in 0..=self.actions.len() {
            if i > 0 {
                let (actor, action) = &self.actions[i - 1];
                g.events.clear();
                g.step(*actor, action.clone()).map_err(|e| bad(&e))?;
            }
            let mut view = g.observe_with_own_hand(seat);
            hands.push(view.players[seat].hand.take());
            frames.push(view);
        }
        Ok(json!({"frames":frames, "hands":hands}))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Page {
    Table,
    Recap,
    Review,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    replay: Replay,
    page: Page,
    seat: Option<usize>,
    number: Option<usize>,
}

pub(super) async fn open(Json(req): Json<Request>) -> ApiResult<Value> {
    let file = req.replay;
    let seat = req.seat.unwrap_or(file.focus);
    let (initial, end) = file.validate(seat)?;
    if matches!(req.page, Page::Table) {
        return Ok(Json(file.frames(initial, seat)?));
    }
    let book = Classroom::from_replay(initial, file.actions);
    match req.page {
        Page::Recap => classroom::recap_book(end.sequence, seat, book).await,
        Page::Review => classroom::review_book(end.sequence, seat, book, req.number).await,
        Page::Table => unreachable!(),
    }
}
