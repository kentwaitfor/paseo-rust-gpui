//! Paseo's own cases for the list of models.

use paseo_composer::models::{
    Active, Entry, Focus, Fold, Heading, Item, List, Models, Move, Offer, Outcome, Pane, Place,
    Provider, Row, Stack, StackState, State,
};
use paseo_composer::profiles::{Look, Profile};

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
        profiles: None,
        can_edit_profiles: true,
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
    state.open(at(provider));
    state.list(offer)
}

fn models(list: &List) -> Vec<&str> {
    let models = list.pane.items().iter().filter_map(|item| match item {
        Item::Model { row, .. } => Some(&*row.model),
        _ => None,
    });
    models.collect()
}

fn at(provider: &str) -> Place {
    Place::Provider(provider.into())
}

fn rail(list: &List) -> Vec<String> {
    let entries = list.rail.iter().map(|entry| match entry {
        Entry::Profiles => "profiles".into(),
        Entry::Provider(one) if one.begins_failed => format!("- {}", one.id),
        Entry::Provider(one) => one.id.clone(),
    });
    entries.collect()
}

fn key(item: &Item) -> String {
    match item.key() {
        Active::Model { provider, model } => format!("{provider}:{model}"),
        Active::Fold(provider) => format!("fold:{provider}"),
        Active::Profile(id) => format!("profile:{id}"),
        Active::CreateProfile => "create".into(),
    }
}

fn active(list: &List) -> Option<String> {
    Some(key(&list.pane.items()[list.active?]))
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
    assert_eq!(
        rail(&list),
        ["claude", "codex", "opencode", "pi", "- copilot"]
    );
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
    assert_eq!(rail(&list)[list.open], "codex");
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

fn loading() -> Pane {
    Pane::Loading {
        label: "OpenCode".into(),
        profiles: Vec::new(),
    }
}

#[test]
fn a_provider_without_models_says_why() {
    assert_eq!(opened(&all(), "opencode").pane, loading());
    let failed = Pane::Failed {
        label: "Copilot".into(),
        provider: "copilot".into(),
        why: "Not signed in".into(),
        profiles: Vec::new(),
    };
    assert_eq!(opened(&all(), "copilot").pane, failed);
}

#[test]
fn it_goes_to_the_first_provider_if_the_open_one_is_gone() {
    let mut state = State::new(&all());
    state.open(at("pi"));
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
        _ => panic!("a search has only models here"),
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
    assert_eq!(rail(&list)[list.open], "codex");
    moves(&mut state, &all, Move::Right);
    assert_eq!(active(&state.list(&all)).as_deref(), Some("codex:gpt-5.4"));
    moves(&mut state, &all, Move::Left);
    moves(&mut state, &all, Move::Return);
    assert_eq!(state.list(&all).focus, Focus::List);

    state.open(at("copilot"));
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
    assert_eq!(stacked(&state).pane, Some(loading()));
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

fn with_profiles(offer: Offer) -> Offer {
    let profile = |id: &str, provider: &str, model: &str, name: &str| Profile {
        id: id.into(),
        provider: provider.into(),
        model: model.into(),
        name: name.into(),
        summary: format!("{provider} · {model}"),
        look: Look::default(),
    };
    let profiles = vec![
        profile("deep-review", "claude", "opus-5.5", "Deep review"),
        profile("quick", "codex", "", "Quick fixes"),
    ];
    Offer {
        profiles: Some(profiles),
        ..offer
    }
}

fn without_profiles(offer: Offer) -> Offer {
    Offer {
        profiles: Some(Vec::new()),
        ..offer
    }
}

fn shown(pane: &Pane) -> Vec<String> {
    pane.items().iter().map(key).collect()
}

#[test]
fn profiles_are_first_in_the_rail() {
    let offer = with_profiles(all());
    let mut state = State::new(&offer);
    let list = state.list(&offer);
    let expected = ["profiles", "claude", "codex", "opencode", "pi", "- copilot"];
    assert_eq!(
        (rail(&list), list.open),
        (expected.map(Into::into).into(), 1)
    );
    state.open(Place::Profiles);
    let pane = state.list(&offer).pane;
    assert_eq!(shown(&pane), ["profile:deep-review", "profile:quick"]);
    assert_eq!((pane.title(), pane.headings()), (Some("Profiles"), vec![]));
    let applied = Outcome::Applied("deep-review".into());
    assert_eq!(state.press(&offer, Move::Return), applied);

    let offer = without_profiles(all());
    assert_eq!(shown(&state.list(&offer).pane), ["create"]);
    assert_eq!(state.press(&offer, Move::Return), Outcome::CreateProfile);
}

#[test]
fn it_opens_with_the_profiles_if_nothing_is_chosen() {
    let none = || offer(vec![copilot(), codex()], "", "");
    let place = |offer: &Offer| {
        let list = State::new(offer).list(offer);
        rail(&list)[list.open].clone()
    };
    assert_eq!(place(&with_profiles(none())), "profiles");
    assert_eq!(place(&without_profiles(none())), "codex");
}

#[test]
fn profiles_are_above_the_models_of_the_only_provider() {
    let one = |provider| with_profiles(offer(vec![provider], "codex", "gpt-5.4-mini"));
    let pane = |provider| {
        let offer = one(provider);
        State::new(&offer).list(&offer)
    };
    let list = pane(codex());
    let expected = [
        "profile:deep-review",
        "profile:quick",
        "codex:gpt-5.4",
        "codex:gpt-5.4-mini",
    ];
    assert_eq!(shown(&list.pane), expected);
    assert_eq!(active(&list).as_deref(), Some("codex:gpt-5.4-mini"));
    let headings = |label: &str| {
        let models = Heading::Models(Some(label.into()));
        vec![(0, Heading::Profiles), (2, models)]
    };
    assert_eq!(list.pane.headings(), headings("Codex"));
    assert_eq!(list.pane.title(), None);
    // They stay of use when the provider has no models.
    for (provider, label) in [(opencode(), "OpenCode"), (copilot(), "Copilot")] {
        let list = pane(provider);
        assert_eq!(shown(&list.pane), expected[..2]);
        assert_eq!(active(&list).as_deref(), Some("profile:deep-review"));
        assert_eq!(list.pane.headings(), headings(label));
    }
    assert_eq!(one(codex()).height(), 96 + 6 * 36);
}

#[test]
fn without_profiles_the_only_provider_offers_to_create_one() {
    let one = without_profiles(offer(vec![codex()], "codex", ""));
    let pane = State::new(&one).list(&one).pane;
    let expected = ["codex:gpt-5.4", "codex:gpt-5.4-mini", "create"];
    assert_eq!(shown(&pane), expected);
    assert_eq!((pane.title(), pane.headings()), (Some("Codex"), vec![]));
    let one = without_profiles(offer(vec![pi()], "pi", ""));
    assert_eq!(one.height(), 96 + 6 * 36);
}

#[test]
fn a_search_finds_profiles_first() {
    let all = with_profiles(all());
    let list = searched(&all, "opus-5.5");
    let expected = ["profile:deep-review", "claude:opus-5.5"];
    assert_eq!(shown(&list.pane)[..2], expected);
    assert_eq!(active(&list).as_deref(), Some("profile:deep-review"));
    let headings = [(0, Heading::Profiles), (1, Heading::Models(None))];
    assert_eq!(
        (list.pane.title(), list.pane.headings()),
        (None, headings.clone().into())
    );
    let only = searched(&all, "quick fixes").pane;
    assert_eq!(only.headings(), headings[..1]);
    assert_eq!(searched(&all, "gemini").pane.headings(), []);
    // The same in a narrow window.
    let mut state = StackState::new(&all);
    state.search("quick fixes");
    let applied = Outcome::Applied("quick".into());
    assert_eq!(state.press(&all, true, Move::Return), applied);
}

#[test]
fn a_model_knows_its_profiles() {
    let all = with_profiles(all());
    let profiles = |provider: Provider| {
        let Models::Ready(rows) = provider.models else {
            panic!("they are there");
        };
        let of = all.profiles_of(&rows[0]);
        of.into_iter().map(|one| one.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(profiles(claude()), ["deep-review"]);
    assert!(profiles(codex()).is_empty());
}
