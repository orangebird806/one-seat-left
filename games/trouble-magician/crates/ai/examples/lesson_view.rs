//! Replay one seat's *observations*, never a privileged game or hidden faces.
//! One JSON array of consecutive observations per line, one lesson out.
//! cargo run --release -p magician-ai --example lesson_view < views.jsonl
use magician_ai::{Agent, lesson::Notebook};
use magician_engine::Observation;
use std::io::{self, BufRead, Write};

fn explain(input: &str) -> Result<serde_json::Value, String> {
    let observations: Vec<Observation> = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let current = observations.last().ok_or("Missing position")?;
    let me = current.viewer.ok_or("Participant view required")?;
    let n = current.players.len();
    if !(2..=5).contains(&n) || me >= n {
        return Err("Invalid seat".into());
    }
    let mut agent = Agent::for_players("expert", n, 0);
    let mut notes = Notebook::default();
    for (i, o) in observations.iter().enumerate() {
        if o.viewer != Some(me) || o.players.len() != n || o.sequence != i as u64 {
            return Err("A single seat's history from the initial observation is required".into());
        }
        agent.observe_lesson(o, &mut notes)?;
    }
    let lesson = agent.lesson_with_notes(current, &mut notes)?;
    if let Some(action) = &lesson.action {
        let decision = agent.clone().decide(current)?;
        assert_eq!(action, &decision.action);
    }
    serde_json::to_value(lesson).map_err(|e| e.to_string())
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let row = explain(&line?).unwrap_or_else(|e| serde_json::json!({"error":e}));
        writeln!(out, "{row}")?;
        out.flush()?;
    }
    Ok(())
}
