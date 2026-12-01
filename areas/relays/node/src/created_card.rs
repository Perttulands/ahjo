use ahjo_relays_contract::{Relay, RelayChange, commands::AddedCard};

#[derive(Clone, Copy)]
pub(crate) enum CreatedCard {
    InputCard,
    Step,
    Gate,
    End,
    Limit,
}

impl CreatedCard {
    pub(crate) fn from_change(change: &RelayChange) -> Option<Self> {
        Some(match change {
            RelayChange::CreateInputCard { .. } => Self::InputCard,
            RelayChange::CreateStep { .. } => Self::Step,
            RelayChange::CreateGate { .. } => Self::Gate,
            RelayChange::CreateEnd { .. } => Self::End,
            RelayChange::CreateLimit { .. } => Self::Limit,
            _ => return None,
        })
    }

    pub(crate) fn added(self, before: &Relay, after: &Relay) -> Option<AddedCard> {
        fn first<'a, T>(before: &[T], after: &'a [T], id: impl Fn(&T) -> &str) -> Option<&'a T> {
            after
                .iter()
                .find(|item| !before.iter().any(|old| id(old) == id(item)))
        }

        match self {
            Self::InputCard => first(&before.input_cards, &after.input_cards, |n| &n.id)
                .cloned()
                .map(AddedCard::InputCard),
            Self::Step => first(&before.steps, &after.steps, |n| &n.id)
                .cloned()
                .map(AddedCard::Step),
            Self::Gate => first(&before.gates, &after.gates, |n| &n.id)
                .cloned()
                .map(AddedCard::Gate),
            Self::End => first(&before.ends, &after.ends, |n| &n.id)
                .cloned()
                .map(AddedCard::End),
            Self::Limit => first(&before.limits, &after.limits, |n| &n.id)
                .cloned()
                .map(AddedCard::Limit),
        }
    }
}
