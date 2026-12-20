use magician_ai::insight::{
    equity::{Position, Table},
    value::INPUT,
};
use magician_engine::Game;

pub struct Sample {
    pub seat: usize,
    pub position: Position,
    pub features: [u8; INPUT],
}
impl Sample {
    pub fn label(self, g: &Game, table: &Table, style: u8, out: &mut Vec<u8>) {
        let start = out.len();
        let result = g.result.as_ref().unwrap();
        let n = g.players.len();
        let mut gain = [0; 5];
        let mut hp = [0; 5];
        for i in 0..n {
            let s = (self.seat + i) % n;
            gain[i] = result.gains[s] as u8;
            hp[i] = g.players[s].hp;
        }
        let next = (g.turn + n - self.seat) % n;
        let win = table.settle(n, self.position.score, gain, hp, next);
        out.extend(self.features);
        for v in win {
            out.extend(((v * 65535.).round() as u16).to_le_bytes());
        }
        out.extend(gain);
        out.extend(hp);
        out.extend(self.position.score);
        out.extend([
            next as u8,
            result.winner.map_or(5, |s| ((s + n - self.seat) % n) as u8),
            u8::from(result.reason == "empty_hand"),
            n as u8,
            style,
            0,
            0,
        ]);
        assert_eq!(out.len() - start, 256);
    }
}
