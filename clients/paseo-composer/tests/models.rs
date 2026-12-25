//! Paseo's own cases for the list of models.

use paseo_composer::models::{
    Active, Focus, Fold, Item, List, Models, Move, Offer, Outcome, Pane, Provider, Row, Stack,
    StackState, State,
};

fn provider(id: &str, label: &str, models: &[&str], older: &[&str]) -> Provider {
    let row = |model: &&str, is_older| Row {
        provider: id.into(),
        provider_label: label.into(),
        model: (*model).into(),
        label: (*model).into(),
        description: Some(format!("{model} description")),
        is_older,
    };
    let models = models.iter().map(|model| row(model, false));
    let older = older.iter().map(|model| row(model, true));
    Provider {
        id: id.into(),
        label: label.into(),
        models: Models::Ready(models.chain(older).collect()),
        picked: Vec::new(),
    }
}

const CURRENT: [&str; 4] = ["opus-5.5", "fable-5.2", "sonnet-5.5", "haiku-5.5"];

fn claude() -> Provider {
    let older: Vec<_> = (1..=15).map(|at| format!("claude-older-{at}")).collect();
    let older: Vec<_> = older.iter().map(String::as_str).collect();
    provider("claude", "Claude", &CURRENT, &older)
}

fn codex() -> Provider {
    provider("codex", "Codex", &["gpt-5.4", "gpt-5.4-mini"], &[])
}

fn pi() -> Provider {
    let models = [
        "anthropic/opus",
        "openai/gpt-5",
        "openai/gpt-5.4",
        "google/gemini",
    ];
    Provider {
        picked: vec!["anthropic/opus".into(), "openai/gpt-5".into()],
        ..provider("pi", "Pi", &models, &[])
    }
}

fn copilot() -> Provider {
    Provider {
        models: Models::Failed("Not signed in".into()),
        ..provider("copilot", "Copilot", &[], &[])
    }
}

fn opencode() -> Provider {
    Provider {
        models: Models::Loading,
        ..provider("opencode", "OpenCode", &[], &[])
    }
}

fn offer(providers: Vec<Provider>, provider: &str, model: &str) -> Offer {
    Offer {
        can_switch: providers.len() > 1,
        providers,
        provider: provider.into(),
        model: model.into(),
    }
}

fn all() -> Offer {
    let providers = vec![claude(), copilot(), codex(), opencode(), pi()];
    offer(providers, "claude", "opus-5.5")
}

fn searched(offer: &Offer, text: &str) -> List {
    let mut state = State::new(offer);
    state.search(text);
    state.list(offer)
}

fn opened(offer: &Offer, provider: &str) -> List {
    let mut state = State::new(offer);
    state.open(provider);
    state.list(offer)
}

fn models(list: &List) -> Vec<&str> {
    let models = list.pane.items().iter().filter_map(|item| match item {
        Item::Model { row, .. } => Some(&*row.model),
        Item::Fold { .. } => None,
    });
    models.collect()
}

fn active(list: &List) -> Option<String> {
    let item = &list.pane.items()[list.active?];
    Some(match item.key() {
        Active::Model { provider, model } => format!("{provider}:{model}"),
        Active::Fold(provider) => format!("fold:{provider}"),
    })
}

#[track_caller]
fn moves(state: &mut State, offer: &Offer, key: Move) {
    assert_eq!(state.press(offer, key), Outcome::Moved);
}

#[test]
fn it_is_as_high_as_all_rows_but_not_with_a_rail() {
    let tall = all().height();
    assert_eq!(offer(vec![codex(), pi()], "codex", "").height(), tall);
    assert_eq!(offer(vec![claude()], "claude", "").height(), tall);
    assert_eq!(offer(vec![codex()], "codex", "").height(), 220);
    assert_eq!(offer(vec![pi()], "pi", "").height(), 96 + 5 * 36);
}

#[test]
fn providers_that_failed_are_at_the_end_of_the_rail() {
    let list = State::new(&all()).list(&all());
    let rail: Vec<_> = list
        .rail
        .iter()
        .map(|railed| (&*railed.id, railed.begins_failed))
        .collect();
    let expected = [
        ("claude", false),
        ("codex", false),
        ("opencode", false),
        ("pi", false),
        ("copilot", true),
    ];
    assert_eq!(rail, expected);
    let one = offer(vec![claude()], "claude", "");
    assert!(State::new(&one).list(&one).rail.is_empty());
}

#[test]
fn it_opens_where_the_chosen_model_is() {
    let list = State::new(&all()).list(&all());
    assert_eq!((list.open, list.focus), (0, Focus::List));
    assert_eq!(active(&list).as_deref(), Some("claude:opus-5.5"));
    // Without one it opens with the first provider that is ready.
    let none = offer(vec![copilot(), opencode(), codex()], "", "");
    let list = State::new(&none).list(&none);
    assert_eq!(list.rail[list.open].id, "codex");
}

#[test]
fn older_models_are_folded() {
    let list = State::new(&all()).list(&all());
    assert_eq!(models(&list), CURRENT);
    let fold = Item::Fold {
        provider: "claude".into(),
        why: Fold::Older,
        count: 15,
        is_open: false,
    };
    assert_eq!(list.pane.items().last(), Some(&fold));

    let mut state = State::new(&all());
    state.toggle("claude", false);
    assert_eq!(models(&state.list(&all())).len(), 19);
    state.toggle("claude", true);
    assert_eq!(models(&state.list(&all())), CURRENT);
}

#[test]
fn a_fold_is_open_if_the_chosen_model_is_in_it() {
    let offer = offer(vec![claude()], "claude", "claude-older-3");
    let list = State::new(&offer).list(&offer);
    assert!(matches!(
        list.pane.items()[4],
        Item::Fold { is_open: true, .. }
    ));
    assert_eq!(models(&list).len(), 19);
    assert_eq!(active(&list).as_deref(), Some("claude:claude-older-3"));
}

#[test]
fn picked_models_are_before_all_others() {
    let list = opened(&all(), "pi");
    assert_eq!(models(&list), ["anthropic/opus", "openai/gpt-5"]);
    let fold = Item::Fold {
        provider: "pi".into(),
        why: Fold::All,
        count: 2,
        is_open: false,
    };
    assert_eq!(list.pane.items().last(), Some(&fold));
}

#[test]
fn a_provider_without_models_says_why() {
    assert_eq!(
        opened(&all(), "opencode").pane,
        Pane::Loading("OpenCode".into())
    );
    let failed = Pane::Failed {
        label: "Copilot".into(),
        provider: "copilot".into(),
        why: "Not signed in".into(),
    };
    assert_eq!(opened(&all(), "copilot").pane, failed);
}

#[test]
fn it_goes_to_the_first_provider_if_the_open_one_is_gone() {
    let mut state = State::new(&all());
    state.open("pi");
    let list = state.list(&offer(vec![claude(), codex()], "claude", ""));
    assert_eq!(list.open, 0);
    assert_eq!(models(&list), CURRENT);
}

#[test]
fn a_search_goes_through_all_providers_and_folds() {
    let all = all();
    let list = searched(&all, "5.4");
    assert_eq!(models(&list), ["gpt-5.4", "gpt-5.4-mini", "openai/gpt-5.4"]);
    assert_eq!(active(&list).as_deref(), Some("codex:gpt-5.4"));
    let fold = |search| match &searched(&all, search).pane.items()[0] {
        Item::Model { fold, .. } => *fold,
        Item::Fold { .. } => panic!("a search has none"),
    };
    assert_eq!(fold("older-1"), Some(Fold::Older));
    assert_eq!(fold("gemini"), Some(Fold::All));
    assert_eq!(fold("gpt-5.4-mini"), None);
    let nothing = Pane::NothingFound("zzzz".into());
    assert_eq!(searched(&all, " zzzz ").pane, nothing);
    assert_eq!(models(&searched(&all, "   ")), CURRENT);
}

#[test]
fn models_that_fit_alike_are_after_those_that_are_not_folded() {
    let own = provider(
        "anthropic",
        "Anthropic",
        &["opus-5.5"],
        &["opus-4.6", "opus-5"],
    );
    let other = provider(
        "openrouter",
        "OpenRouter",
        &[
            "openrouter/mistralai/codestral-2508",
            "openrouter/anthropic/claude-sonnet-4.6",
        ],
        &[],
    );
    let offer = offer(vec![other, own], "", "");
    assert_eq!(
        models(&searched(&offer, "opus"))[..3],
        ["opus-5.5", "opus-4.6", "opus-5"]
    );
    assert_eq!(models(&searched(&offer, "opus 4.6"))[0], "opus-4.6");
}

#[test]
fn the_arrows_go_around() {
    let all = all();
    let mut state = State::new(&all);
    moves(&mut state, &all, Move::Down);
    assert_eq!(
        active(&state.list(&all)).as_deref(),
        Some("claude:fable-5.2")
    );
    let fable = Outcome::Chosen {
        provider: "claude".into(),
        model: "fable-5.2".into(),
    };
    assert_eq!(state.press(&all, Move::Return), fable);
    moves(&mut state, &all, Move::Up);
    moves(&mut state, &all, Move::Up);
    assert_eq!(active(&state.list(&all)).as_deref(), Some("fold:claude"));
    moves(&mut state, &all, Move::Return);
    let list = state.list(&all);
    assert_eq!(models(&list).len(), 19);
    assert_eq!(active(&list).as_deref(), Some("fold:claude"));
}

#[test]
fn left_and_right_go_to_the_rail_and_back() {
    let all = all();
    let mut state = State::new(&all);
    moves(&mut state, &all, Move::Left);
    let list = state.list(&all);
    assert_eq!((list.focus, list.active), (Focus::Rail, None));
    moves(&mut state, &all, Move::Down);
    let list = state.list(&all);
    assert_eq!(list.rail[list.open].id, "codex");
    moves(&mut state, &all, Move::Right);
    assert_eq!(active(&state.list(&all)).as_deref(), Some("codex:gpt-5.4"));
    moves(&mut state, &all, Move::Left);
    moves(&mut state, &all, Move::Return);
    assert_eq!(state.list(&all).focus, Focus::List);

    state.open("copilot");
    moves(&mut state, &all, Move::Left);
    assert_eq!(state.press(&all, Move::Right), Outcome::NotHeard);
}

#[test]
fn left_and_right_are_for_the_caret_without_a_rail() {
    let all = all();
    let mut state = State::new(&all);
    state.search("gpt");
    assert_eq!(state.press(&all, Move::Left), Outcome::NotHeard);
    assert_eq!(state.press(&all, Move::Right), Outcome::NotHeard);
    let one = offer(vec![claude()], "claude", "");
    assert_eq!(State::new(&one).press(&one, Move::Left), Outcome::NotHeard);
}

fn stacked(state: &StackState) -> Stack {
    state.stack(&all(), true)
}

fn keys(stack: &Stack) -> Vec<String> {
    let key = |item: &Item| match item.key() {
        Active::Model { provider, model } => format!("{provider}:{model}"),
        Active::Fold(provider) => format!("fold:{provider}"),
    };
    stack.items().iter().map(key).collect()
}

fn models_of(stack: &Stack) -> Vec<String> {
    let own = |key: String| key.split_once(':').map(|(_, model)| model.to_owned());
    keys(stack).into_iter().filter_map(own).collect()
}

fn open_one(stack: &Stack) -> Option<&str> {
    stack.open.map(|open| &*stack.providers[open].id)
}

#[test]
fn a_stack_opens_at_the_chosen_provider() {
    let stack = stacked(&StackState::new(&all()));
    let ids: Vec<_> = stack.providers.iter().map(|one| &*one.id).collect();
    assert_eq!(ids, ["claude", "codex", "opencode", "pi", "copilot"]);
    assert_eq!((stack.open, stack.is_alone()), (Some(0), false));
    let first = [
        "claude:opus-5.5",
        "claude:fable-5.2",
        "claude:sonnet-5.5",
        "claude:haiku-5.5",
        "fold:claude",
    ];
    assert_eq!(keys(&stack), first);
    assert_eq!((stack.chosen, stack.active), (Some(0), None));
    let none = offer(vec![copilot(), opencode(), codex()], "", "");
    let stack = StackState::new(&none).stack(&none, true);
    assert_eq!(open_one(&stack), Some("codex"));
}

#[test]
fn one_provider_of_a_stack_is_open_at_most() {
    let mut state = StackState::new(&all());
    state.toggle("pi");
    let stack = stacked(&state);
    assert_eq!(open_one(&stack), Some("pi"));
    let first = ["pi:anthropic/opus", "pi:openai/gpt-5", "fold:pi"];
    assert_eq!(
        (keys(&stack), stack.chosen),
        (first.map(String::from).into(), None)
    );
    state.toggle("pi");
    let stack = stacked(&state);
    assert_eq!((stack.open, &stack.pane), (None, &None));
    // A search comes back to where it was.
    state.search("opus");
    assert!(stacked(&state).is_search());
    state.search("");
    assert_eq!(stacked(&state), stack);
}

#[test]
fn a_stack_shows_why_a_provider_has_no_models() {
    let mut state = StackState::new(&all());
    state.toggle("opencode");
    let loading = Pane::Loading("OpenCode".into());
    assert_eq!(stacked(&state).pane, Some(loading));
    state.toggle("copilot");
    let pane = stacked(&state).pane;
    assert!(matches!(pane, Some(Pane::Failed { why, .. }) if why == "Not signed in"));
    let none = Offer::default();
    let mut state = StackState::new(&none);
    state.search("opus");
    let stack = state.stack(&none, true);
    assert_eq!((stack.providers.len(), stack.pane), (0, None));
}

#[test]
fn a_fold_of_a_stack_opens() {
    let mut state = StackState::new(&all());
    state.toggle_fold("claude", false);
    let shown = keys(&stacked(&state));
    assert_eq!((shown.len(), &*shown[5]), (20, "claude:claude-older-1"));
    let folded = offer(vec![claude(), pi()], "claude", "claude-older-3");
    let stack = StackState::new(&folded).stack(&folded, true);
    let chosen = &keys(&stack)[stack.chosen.expect("it is there")];
    assert_eq!(chosen, "claude:claude-older-3");
}

#[test]
fn a_provider_that_is_alone_stays_open() {
    let one = offer(vec![codex()], "codex", "gpt-5.4");
    let mut state = StackState::new(&one);
    let stack = state.stack(&one, true);
    assert!(stack.is_alone());
    assert_eq!(keys(&stack), ["codex:gpt-5.4", "codex:gpt-5.4-mini"]);
    state.toggle("codex");
    assert_eq!(state.stack(&one, true), stack);
}

#[test]
fn a_stack_searches_everywhere() {
    let mut state = StackState::new(&all());
    state.search("older-12");
    let stack = stacked(&state);
    let Some(Pane::Found(found)) = &stack.pane else {
        panic!("{stack:?}");
    };
    let fold = Some(Fold::Older);
    assert!(matches!(&found[..], [Item::Model { fold: is, .. }] if *is == fold));
    state.search(" zzz ");
    let nothing = Pane::NothingFound("zzz".into());
    assert_eq!(stacked(&state).pane, Some(nothing));
}

#[test]
fn the_keys_go_through_a_stack() {
    let (all, mut state) = (all(), StackState::new(&all()));
    // Nothing is taken before the user went somewhere.
    assert_eq!(state.press(&all, true, Move::Return), Outcome::NotHeard);
    let goes = |state: &mut StackState, key| {
        assert_eq!(state.press(&all, true, key), Outcome::Moved);
        let stack = stacked(state);
        keys(&stack)[stack.active.expect("something is active")].clone()
    };
    assert_eq!(goes(&mut state, Move::Down), "claude:fable-5.2");
    assert_eq!(goes(&mut state, Move::Up), "claude:opus-5.5");
    assert_eq!(goes(&mut state, Move::Up), "fold:claude");
    assert_eq!(goes(&mut state, Move::Return), "fold:claude");
    assert_eq!(keys(&stacked(&state)).len(), 20);
    state.toggle("codex");
    assert_eq!(stacked(&state).active, None);
    assert_eq!(goes(&mut state, Move::Up), "codex:gpt-5.4-mini");
    state.search("5.5");
    assert_eq!(stacked(&state).active, Some(0));
    // A phone shows nothing as active, but its Return takes the first too.
    assert_eq!(state.stack(&all, false).active, None);
    let first = Outcome::Chosen {
        provider: "claude".into(),
        model: models_of(&stacked(&state))[0].clone(),
    };
    assert_eq!(state.press(&all, false, Move::Return), first);
}
