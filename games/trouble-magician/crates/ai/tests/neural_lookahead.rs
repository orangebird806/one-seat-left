use magician_ai::neural;
use magician_engine::Game;
#[test]
fn lookahead_is_legal_and_independent_of_actual_hidden_world() {
    let mut game = Game::new(2, 71, 0).unwrap();
    game.players[0].score = 5;
    game.players[1].score = 5;
    let mut other = game.clone();
    other.rng = 891;
    let old = (1..=8).find(|&s| other.players[0].hand[s] > 0).unwrap();
    let index = other.deck.iter().position(|&s| s as usize != old).unwrap();
    let new = other.deck[index] as usize;
    other.players[0].hand[old] -= 1;
    other.players[0].hand[new] += 1;
    other.deck[index] = old as u8;
    let o = game.observe(Some(0));
    let o2 = other.observe(Some(0));
    assert_eq!(
        serde_json::to_value(&o).unwrap(),
        serde_json::to_value(&o2).unwrap()
    );
    let mut net = neural::promoted_network(2).unwrap();
    net.lookahead_samples = 2;
    net.lookahead_confidence = 1.;
    net.validate().unwrap();
    for terminal in [false, true] {
        net.lookahead_terminal = terminal;
        let d = neural::decide(&mut neural::base_agent(932), &net, &o).unwrap();
        let d2 = neural::decide(&mut neural::base_agent(932), &net, &o2).unwrap();
        assert_eq!(d.action, d2.action);
        assert!(o.legal_actions.contains(&d.action));
        assert_eq!(d.samples, 2);
    }
    net.lookahead_samples = 0;
    net.terminal_guard = true;
    assert!(
        net.validate().is_err(),
        "legacy runtime must not silently ignore a guard"
    );
    net.schema = "public-belief-256-v4".into();
    net.validate().unwrap();
    let d = neural::decide(&mut neural::base_agent(932), &net, &o).unwrap();
    let d2 = neural::decide(&mut neural::base_agent(932), &net, &o2).unwrap();
    assert_eq!(d.action, d2.action);
    assert!(o.legal_actions.contains(&d.action));
    assert_eq!(d.samples, 0);
}
