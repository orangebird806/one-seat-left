//! Scan an existing classroom once, on demand. Each decision is evaluated
//! before applying the student's move. An unlucky die, a revealed hand, or a
//! subsequent win is never a feature for ranking that decision.
use super::*;
use magician_ai::Decision;

#[derive(Serialize)]
struct Choice {
    action: Action,
    // A stop has no hit chance. A legal but unevaluated move has no
    // planner score, even when the hand rules it out with certainty.
    hit: Option<f64>,
    value: Option<f64>,
}

impl Choice {
    fn at(d: &Decision, action: &Action) -> Self {
        let hit = match action {
            Action::Cast { spell } => Some(d.probabilities[*spell as usize]),
            _ => None,
        };
        Self {
            action: action.clone(),
            hit,
            value: d
                .estimates
                .iter()
                .find(|e| e.action == *action)
                .map(|e| e.value),
        }
    }
}

#[derive(Serialize)]
struct Entry {
    number: usize,
    round: u32,
    hp: u8,
    score: u32,
    hand_count: u8,
    can_stop: bool,
    played: Choice,
    advice: Choice,
}

fn entries(book: Classroom, seat: usize) -> Result<Vec<Entry>, String> {
    let last = decisions(&book, seat)
        .next_back()
        .ok_or("No previous move")?;
    let mut game = book.initial.ok_or("No initial deal")?;
    let mut agent = Agent::new(book.version, 0, book.version.default_budget());
    let mut rows = vec![];
    for (idx, (actor, action)) in book.actions.into_iter().take(last).enumerate() {
        let o = game.observe(Some(seat));
        if actor == seat && matches!(action, Action::Cast { .. } | Action::Stop) {
            // The regular policy is the same one the annotated lesson
            // replays. Only the full review needs the expensive probes.
            let d = agent.decide(&o)?;
            let me = &o.players[seat];
            rows.push(Entry {
                number: idx + 1,
                round: o.round,
                hp: me.hp,
                score: me.score,
                hand_count: me.hand_count,
                can_stop: o.legal_actions.contains(&Action::Stop),
                played: Choice::at(&d, &action),
                advice: Choice::at(&d, &d.action),
            });
        } else {
            agent.observe(&o)?;
        }
        if idx + 1 < last {
            game.step(actor, action)?;
        }
    }
    Ok(rows)
}

pub(crate) async fn recap(
    State(shared): State<Shared>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Value> {
    let (revision, seat, book) = {
        let store = shared.lock().await;
        let room = find(&store, &code)?;
        let seat = student(room, &headers)?;
        let book = room.classroom.as_ref().unwrap();
        (room.revision, seat, book.clone())
    };
    recap_book(revision, seat, book).await
}

pub(crate) async fn recap_book(revision: u64, seat: usize, book: Classroom) -> ApiResult<Value> {
    if decisions(&book, seat).next().is_none() {
        return Err(bad("还没有可以复盘的出招"));
    }
    let permit = LIMIT.acquire().await.map_err(|_| bad("导师暂时离席"))?;
    let rows = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        entries(book, seat)
    })
    .await
    .map_err(|_| bad("暂时无法读取导师笔记"))?
    .map_err(|e| {
        eprintln!("Classroom recap failed: {e}");
        bad("暂时无法整理这份笔记")
    })?;
    Ok(Json(
        json!({"revision":revision,"seat":seat,"entries":rows}),
    ))
}
