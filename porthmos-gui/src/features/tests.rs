//! The spike: does a macro-generated envelope work with iced's `Task::map`, `Subscription::map` and the
//! multi-window `FromWindow` wrapper? `Msg` below has the same shape as the shell's `Message` for those three.

use futures_util_alias::StreamExt;
use iced::{Subscription, Task, window};
use porthmos_core::{Envelope, FeatureId, Severity, Summary};

use super::*;

mod futures_util_alias {
    pub use iced::futures::StreamExt;
}

const PROBE: FeatureId = FeatureId("probe");

#[derive(Debug, Clone, PartialEq)]
enum ProbeMessage {
    Ping,
    Pong(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum ProbeModal {
    Ask(String),
}

#[derive(Default)]
struct Probe {
    pongs: Vec<u32>,
    modal_accepted: Vec<String>,
}

impl FeatureView for Probe {
    type Message = ProbeMessage;
    type Modal = ProbeModal;

    const ID: FeatureId = PROBE;

    fn event(&mut self, shell: &mut Shell<'_, ProbeModal>, event: &Envelope) -> Task<ProbeMessage> {
        match event.payload::<u32>() {
            Some(number) => {
                shell.notice(Severity::Info, format!("event {number}"));
                Task::done(ProbeMessage::Pong(*number))
            }
            None => Task::none(),
        }
    }

    fn update(&mut self, shell: &mut Shell<'_, ProbeModal>, message: ProbeMessage) -> Task<ProbeMessage> {
        match message {
            ProbeMessage::Ping => {
                shell.modal(ProbeModal::Ask("really?".to_string()));
                shell.show(PROBE);
                Task::perform(async { 7 }, ProbeMessage::Pong)
            }
            ProbeMessage::Pong(number) => {
                self.pongs.push(number);
                Task::none()
            }
        }
    }

    fn subscription(&self) -> Subscription<ProbeMessage> {
        Subscription::run(|| iced::futures::stream::iter([ProbeMessage::Pong(1)]))
    }

    fn summary(&self) -> Summary {
        Summary { active: self.pongs.len(), ..Summary::default() }
    }

    fn rail_entry(&self) -> Option<RailEntry> {
        Some(RailEntry { group: RailGroup::Server, priority: 5, title: "Probe".to_string(), action: "show_probe" })
    }

    fn actions() -> &'static [FeatureAction] {
        &[FeatureAction { name: "show_probe", title: || "Show probe".to_string() }]
    }

    fn action_available(&self, name: &'static str) -> bool {
        name == "show_probe" && self.pongs.len() < 2
    }

    fn run_action(&mut self, shell: &mut Shell<'_, ProbeModal>, _name: &'static str) -> Task<ProbeMessage> {
        shell.show(PROBE);
        Task::none()
    }

    fn modal_accepted(&mut self, _shell: &mut Shell<'_, ProbeModal>, modal: ProbeModal) -> Task<ProbeMessage> {
        let ProbeModal::Ask(question) = modal;
        self.modal_accepted.push(question);
        Task::none()
    }

    fn modal_refuses(&mut self, modal: &mut ProbeModal) -> bool {
        let ProbeModal::Ask(question) = modal;
        question.is_empty()
    }
}

mod envelope {
    use super::*;
    features! { probe: Probe(super::Probe) }
}

use envelope::{FeatureMessage, FeatureModal, Features};

/// Shaped like the shell's `Message`: a feature variant, and the multi-window wrapper around any message.
#[derive(Debug, Clone)]
enum Msg {
    Feature(FeatureMessage),
    FromWindow(window::Id, Box<Msg>),
    Other,
}

fn features() -> Features {
    Features { probe: Probe::default() }
}

fn inputs() -> Inputs<'static> {
    Inputs { open: vec!["web".to_string()], active: Some("web".to_string()), entries: &[] }
}

/// What the shell's `handle` does with a message, including unwrapping `FromWindow`.
fn handle(features: &mut Features, message: Msg) -> Vec<Task<Msg>> {
    match message {
        Msg::FromWindow(window, inner) => {
            let _from: window::Id = window;
            handle(features, *inner)
        }
        Msg::Feature(message) => vec![features.update(inputs(), message).task.map(Msg::Feature)],
        Msg::Other => Vec::new(),
    }
}

async fn run(task: Task<Msg>) -> Vec<Msg> {
    let Some(stream) = iced_runtime::task::into_stream(task) else {
        return Vec::new();
    };
    stream
        .filter_map(|action| async move {
            match action {
                iced_runtime::Action::Output(message) => Some(message),
                _ => None,
            }
        })
        .collect()
        .await
}

#[tokio::test]
async fn a_feature_task_survives_task_map_through_both_enums() {
    let mut features = features();
    let tasks = handle(&mut features, Msg::Feature(FeatureMessage::Probe(ProbeMessage::Ping)));
    let mut results = Vec::new();
    for task in tasks {
        results.extend(run(task).await);
    }
    assert!(matches!(results.as_slice(), [Msg::Feature(FeatureMessage::Probe(ProbeMessage::Pong(7)))]));
}

#[tokio::test]
async fn a_feature_message_inside_from_window_reaches_the_feature() {
    let mut features = features();
    let wrapped =
        Msg::FromWindow(window::Id::unique(), Box::new(Msg::Feature(FeatureMessage::Probe(ProbeMessage::Pong(3)))));
    let tasks = handle(&mut features, wrapped);
    assert_eq!(features.probe.pongs, vec![3]);
    assert!(run(tasks.into_iter().next().unwrap()).await.is_empty());
    assert!(handle(&mut features, Msg::Other).is_empty());
}

#[test]
fn a_feature_subscription_maps_into_the_shell_message() {
    let features = features();
    // `Subscription::map` panics at once if the mapper captures; a variant constructor must not.
    let _mapped: Subscription<Msg> = Subscription::batch([features.subscription().map(Msg::Feature)]);
}

#[tokio::test]
async fn an_engine_event_is_routed_by_feature_id() {
    let mut features = features();
    assert!(features.event(inputs(), &Envelope::new(FeatureId("other"), 1u32)).is_none());
    let outcome = features.event(inputs(), &Envelope::new(PROBE, 9u32)).expect("the probe is addressed");
    assert!(matches!(outcome.effects.as_slice(), [Effect::Notice(Severity::Info, text)] if text == "event 9"));
    let results = run(outcome.task.map(Msg::Feature)).await;
    assert!(matches!(results.as_slice(), [Msg::Feature(FeatureMessage::Probe(ProbeMessage::Pong(9)))]));
}

#[test]
fn update_hands_back_the_effects_with_the_modal_wrapped_in_the_envelope() {
    let mut features = features();
    let outcome = features.update(inputs(), FeatureMessage::Probe(ProbeMessage::Ping));
    assert_eq!(
        outcome.effects,
        vec![Effect::Modal(FeatureModal::Probe(ProbeModal::Ask("really?".to_string()))), Effect::Show(PROBE),]
    );
}

#[test]
fn the_registrations_are_collected_for_the_shell() {
    let mut features = features();
    let rail = features.rail_entries();
    assert_eq!(rail.len(), 1);
    assert_eq!(rail[0].0, PROBE);
    assert_eq!((rail[0].1.group, rail[0].1.priority), (RailGroup::Server, 5));
    let actions = Features::actions();
    assert_eq!(actions.len(), 1);
    assert_eq!((actions[0].1.title)(), "Show probe");
    assert!(features.action_available(PROBE, "show_probe"));
    features.probe.pongs = vec![1, 2];
    assert!(!features.action_available(PROBE, "show_probe"));
    assert!(!features.action_available(FeatureId("other"), "show_probe"));
    assert_eq!(features.summary(PROBE).active, 2);
    assert_eq!(features.summary(FeatureId("other")), Summary::default());
    let outcome = features.run_action(inputs(), PROBE, "show_probe").expect("the probe owns the action");
    assert_eq!(outcome.effects, vec![Effect::Show(PROBE)]);
    assert!(features.run_action(inputs(), FeatureId("other"), "show_probe").is_none());
}

#[test]
fn a_modal_is_accepted_or_refused_by_its_feature() {
    let mut features = features();
    let mut empty = FeatureModal::Probe(ProbeModal::Ask(String::new()));
    assert!(features.modal_refuses(&mut empty));
    assert_eq!(features.modal_enter(&empty), Enter::Ignored);
    let asked = FeatureModal::Probe(ProbeModal::Ask("go?".to_string()));
    features.modal_accepted(inputs(), asked);
    assert_eq!(features.probe.modal_accepted, vec!["go?"]);
}
