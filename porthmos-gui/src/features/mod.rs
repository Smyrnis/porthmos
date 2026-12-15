//! The desktop half of a feature, and the one list that plugs features into the shell.
//!
//! A feature implements `porthmos_kernel::Feature` for the engine and [`FeatureView`] here. The `features!` macro
//! turns the list of `FeatureView`s into the shell's envelope: one message enum, one modal enum and one struct, so
//! every `match` over them stays exhaustive and the shell never names a feature anywhere else.

use iced::{Element, Subscription, Task};
pub use porthmos_core::FeatureId;
use porthmos_core::{Command, Envelope, Severity, Summary, profiles::ConnectionEntry};

use crate::theme::Palette;

pub mod tunnels;

/// The tunnels feature, for the parts of the shell that read what it reports.
pub const TUNNELS: FeatureId = <tunnels::Tunnels as FeatureView>::ID;

/// What a feature may read from the shell while it handles one message.
pub struct Shell<'a, Modal> {
    /// Names of the connections with a live session, in tab order.
    pub open: Vec<String>,
    /// The connection of the active tab.
    pub active: Option<String>,
    pub entries: &'a [ConnectionEntry],
    effects: Vec<Effect<Modal>>,
}

/// What a feature asks the shell to do once its handler returns.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect<Modal> {
    Command(Command),
    Notice(Severity, String),
    /// Switch the main area to the page of a feature.
    Show(FeatureId),
    Modal(Modal),
    /// Press the accept button of the dialog in front.
    AcceptModal,
}

impl<'a, Modal> Shell<'a, Modal> {
    pub fn new(open: Vec<String>, active: Option<String>, entries: &'a [ConnectionEntry]) -> Self {
        Self { open, active, entries, effects: Vec::new() }
    }

    pub fn send(&mut self, command: Command) {
        self.effects.push(Effect::Command(command));
    }

    pub fn notice(&mut self, severity: Severity, text: impl Into<String>) {
        self.effects.push(Effect::Notice(severity, text.into()));
    }

    pub fn show(&mut self, feature: FeatureId) {
        self.effects.push(Effect::Show(feature));
    }

    pub fn modal(&mut self, modal: Modal) {
        self.effects.push(Effect::Modal(modal));
    }

    pub fn accept_modal(&mut self) {
        self.effects.push(Effect::AcceptModal);
    }

    pub fn into_effects<Outer>(self, wrap: impl Fn(Modal) -> Outer) -> Vec<Effect<Outer>> {
        self.effects
            .into_iter()
            .map(|effect| match effect {
                Effect::Command(command) => Effect::Command(command),
                Effect::Notice(severity, text) => Effect::Notice(severity, text),
                Effect::Show(feature) => Effect::Show(feature),
                Effect::Modal(modal) => Effect::Modal(wrap(modal)),
                Effect::AcceptModal => Effect::AcceptModal,
            })
            .collect()
    }
}

/// A feature's main page: the header and the body.
pub struct Page<'a, Message> {
    pub title: String,
    pub summary: Option<String>,
    pub controls: Vec<Element<'a, Message>>,
    pub body: Element<'a, Message>,
}

/// A dialog of a feature. The shell draws the frame and the buttons.
pub struct ModalContent<'a, Message> {
    pub title: String,
    pub body: Element<'a, Message>,
    pub accept: String,
    pub cancel: String,
    /// The accept button asks for care (a delete).
    pub cautious: bool,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailGroup {
    Connections,
    Server,
    Activity,
}

/// A page the side panel lists. `priority` orders it among the entries of its group (lower first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RailEntry {
    pub group: RailGroup,
    pub priority: u8,
    pub title: String,
    /// The name of the action that opens the page (one of `actions`).
    pub action: &'static str,
}

/// A command the user can bind a key to and find in the palette. `name` is the key in the shortcuts file.
#[derive(Debug, Clone, Copy)]
pub struct FeatureAction {
    pub name: &'static str,
    pub title: fn() -> String,
}

/// What Enter does in a dialog: nothing (a form handles it), accepts (a harmless question) or declines (a risky one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enter {
    Ignored,
    Accepts,
    Declines,
}

pub trait FeatureView {
    type Message: Clone + std::fmt::Debug + Send + 'static;
    type Modal: Clone + std::fmt::Debug + PartialEq;

    const ID: FeatureId;

    /// An event the engine half of this feature sent.
    fn event(&mut self, shell: &mut Shell<'_, Self::Modal>, event: &Envelope) -> Task<Self::Message>;

    fn update(&mut self, shell: &mut Shell<'_, Self::Modal>, message: Self::Message) -> Task<Self::Message>;

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    /// What other parts of the shell may read: the status bar, the side panel, the health glance.
    fn summary(&self) -> Summary {
        Summary::default()
    }

    fn rail_entry(&self) -> Option<RailEntry> {
        None
    }

    /// `width` is the width of the main area.
    fn page<'a>(&'a self, _palette: &'a Palette, _width: f32) -> Option<Page<'a, Self::Message>> {
        None
    }

    /// The actions of the feature. They are known without an instance because the shortcut file names them.
    fn actions() -> &'static [FeatureAction] {
        &[]
    }

    fn action_available(&self, _name: &'static str) -> bool {
        true
    }

    fn run_action(&mut self, _shell: &mut Shell<'_, Self::Modal>, _name: &'static str) -> Task<Self::Message> {
        Task::none()
    }

    fn modal<'a>(&'a self, _modal: &'a Self::Modal, _palette: &'a Palette) -> Option<ModalContent<'a, Self::Message>> {
        None
    }

    /// The user pressed accept. `modal` is the dialog as it was.
    fn modal_accepted(&mut self, _shell: &mut Shell<'_, Self::Modal>, _modal: Self::Modal) -> Task<Self::Message> {
        Task::none()
    }

    /// Accept is refused and the dialog stays (a form with invalid input).
    fn modal_refuses(&mut self, _modal: &mut Self::Modal) -> bool {
        false
    }

    /// What the Enter key does while this dialog is shown.
    fn modal_enter(&self, _modal: &Self::Modal) -> Enter {
        Enter::Ignored
    }
}

/// Builds the shell's envelope from the list of features.
///
/// ```ignore
/// features! { tunnels: Tunnels(tunnels::Tunnels) }
/// ```
///
/// generates `FeatureMessage`, `FeatureModal`, `Features` and the routing between them.
macro_rules! features {
    ($($field:ident: $Variant:ident($Ty:ty)),* $(,)?) => {
        /// A message for one feature's desktop half.
        #[derive(Debug, Clone)]
        pub enum FeatureMessage {
            $($Variant(<$Ty as $crate::features::FeatureView>::Message)),*
        }

        /// A dialog of one feature.
        #[derive(Debug, Clone, PartialEq)]
        pub enum FeatureModal {
            $($Variant(<$Ty as $crate::features::FeatureView>::Modal)),*
        }

        pub type Effects = Vec<$crate::features::Effect<FeatureModal>>;

        /// What a feature did in one call: more work, and requests to the shell.
        pub struct Outcome {
            pub task: iced::Task<FeatureMessage>,
            pub effects: Effects,
        }

        pub struct Features {
            $(pub $field: $Ty),*
        }

        #[allow(dead_code, unused_variables, unused_mut, clippy::match_single_binding)]
        impl Features {
            pub fn update(&mut self, inputs: $crate::features::Inputs<'_>, message: FeatureMessage) -> Outcome {
                match message {
                    $(FeatureMessage::$Variant(message) => {
                        let mut shell = inputs.shell();
                        let task = self.$field.update(&mut shell, message).map(FeatureMessage::$Variant);
                        Outcome { task, effects: shell.into_effects(FeatureModal::$Variant) }
                    })*
                }
            }

            /// Hands an engine event to the feature it names; `None` when no feature does.
            pub fn event(&mut self, inputs: $crate::features::Inputs<'_>, event: &porthmos_core::Envelope) -> Option<Outcome> {
                $(if event.to() == <$Ty as $crate::features::FeatureView>::ID {
                    let mut shell = inputs.shell();
                    let task = self.$field.event(&mut shell, event).map(FeatureMessage::$Variant);
                    return Some(Outcome { task, effects: shell.into_effects(FeatureModal::$Variant) });
                })*
                None
            }

            pub fn subscription(&self) -> iced::Subscription<FeatureMessage> {
                iced::Subscription::batch([
                    $($crate::features::FeatureView::subscription(&self.$field).map(FeatureMessage::$Variant)),*
                ])
            }

            pub fn summary(&self, id: porthmos_core::FeatureId) -> porthmos_core::Summary {
                $(if id == <$Ty as $crate::features::FeatureView>::ID {
                    return $crate::features::FeatureView::summary(&self.$field);
                })*
                porthmos_core::Summary::default()
            }

            pub fn rail_entries(&self) -> Vec<(porthmos_core::FeatureId, $crate::features::RailEntry)> {
                let mut entries = Vec::new();
                $(if let Some(entry) = $crate::features::FeatureView::rail_entry(&self.$field) {
                    entries.push((<$Ty as $crate::features::FeatureView>::ID, entry));
                })*
                entries
            }

            /// Every action the plugged-in features register, in registration order.
            pub fn actions() -> Vec<(porthmos_core::FeatureId, $crate::features::FeatureAction)> {
                let mut actions = Vec::new();
                $(for action in <$Ty as $crate::features::FeatureView>::actions() {
                    actions.push((<$Ty as $crate::features::FeatureView>::ID, *action));
                })*
                actions
            }

            pub fn action_available(&self, id: porthmos_core::FeatureId, name: &'static str) -> bool {
                $(if id == <$Ty as $crate::features::FeatureView>::ID {
                    return $crate::features::FeatureView::action_available(&self.$field, name);
                })*
                false
            }

            pub fn run_action(&mut self, inputs: $crate::features::Inputs<'_>, id: porthmos_core::FeatureId, name: &'static str) -> Option<Outcome> {
                $(if id == <$Ty as $crate::features::FeatureView>::ID {
                    let mut shell = inputs.shell();
                    let task = self.$field.run_action(&mut shell, name).map(FeatureMessage::$Variant);
                    return Some(Outcome { task, effects: shell.into_effects(FeatureModal::$Variant) });
                })*
                None
            }

            pub fn page<'a>(&'a self, id: porthmos_core::FeatureId, palette: &'a $crate::theme::Palette, width: f32) -> Option<$crate::features::Page<'a, FeatureMessage>> {
                $(if id == <$Ty as $crate::features::FeatureView>::ID {
                    let page = $crate::features::FeatureView::page(&self.$field, palette, width)?;
                    return Some($crate::features::Page {
                        title: page.title,
                        summary: page.summary,
                        controls: page.controls.into_iter().map(|control| control.map(FeatureMessage::$Variant)).collect(),
                        body: page.body.map(FeatureMessage::$Variant),
                    });
                })*
                None
            }

            pub fn modal<'a>(&'a self, modal: &'a FeatureModal, palette: &'a $crate::theme::Palette) -> Option<$crate::features::ModalContent<'a, FeatureMessage>> {
                match *modal {
                    $(FeatureModal::$Variant(ref inner) => {
                        let content = $crate::features::FeatureView::modal(&self.$field, inner, palette)?;
                        Some($crate::features::ModalContent {
                            title: content.title,
                            body: content.body.map(FeatureMessage::$Variant),
                            accept: content.accept,
                            cancel: content.cancel,
                            cautious: content.cautious,
                            width: content.width,
                        })
                    })*
                }
            }

            pub fn modal_accepted(&mut self, inputs: $crate::features::Inputs<'_>, modal: FeatureModal) -> Outcome {
                match modal {
                    $(FeatureModal::$Variant(modal) => {
                        let mut shell = inputs.shell();
                        let task = self.$field.modal_accepted(&mut shell, modal).map(FeatureMessage::$Variant);
                        Outcome { task, effects: shell.into_effects(FeatureModal::$Variant) }
                    })*
                }
            }

            pub fn modal_refuses(&mut self, modal: &mut FeatureModal) -> bool {
                match *modal {
                    $(FeatureModal::$Variant(ref mut inner) => self.$field.modal_refuses(inner)),*
                }
            }

            pub fn modal_enter(&self, modal: &FeatureModal) -> $crate::features::Enter {
                match *modal {
                    $(FeatureModal::$Variant(ref inner) => self.$field.modal_enter(inner)),*
                }
            }
        }
    };
}

/// What the shell lends a feature for one call, before the feature's modal type is known.
#[derive(Clone)]
pub struct Inputs<'a> {
    pub open: Vec<String>,
    pub active: Option<String>,
    pub entries: &'a [ConnectionEntry],
}

impl<'a> Inputs<'a> {
    pub fn shell<Modal>(&self) -> Shell<'a, Modal> {
        Shell::new(self.open.clone(), self.active.clone(), self.entries)
    }
}

features! { tunnels: Tunnels(tunnels::Tunnels) }

#[cfg(test)]
mod tests;
