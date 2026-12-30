use std::fmt;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(UserId);
id!(OperatorId);
id!(
    /// Accounts are numbered in the order they were opened, from 0.
    AccountId
);
id!(
    /// Transfers are numbered in the order they were posted, from 0.
    TransferId
);

/// Who sends a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Actor {
    User(UserId),
    Operator(OperatorId),
}

/// Three uppercase ASCII letters, such as `EUR`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Currency(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidCurrency;

impl Currency {
    pub fn parse(raw: &str) -> Result<Self, InvalidCurrency> {
        if raw.len() == 3 && raw.bytes().all(|byte| byte.is_ascii_uppercase()) {
            Ok(Self(raw.to_owned()))
        } else {
            Err(InvalidCurrency)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Between 1 and 255 visible ASCII characters, chosen by the caller.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IdempotencyKey(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidKey;

impl IdempotencyKey {
    pub fn parse(raw: &str) -> Result<Self, InvalidKey> {
        if (1..=255).contains(&raw.len()) && raw.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(raw.to_owned()))
        } else {
            Err(InvalidKey)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Customer accounts belong to a user. System accounts are where money enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    Customer(UserId),
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub kind: AccountKind,
    pub currency: Currency,
    /// In minor units, such as cents.
    pub balance: i64,
}

/// A transfer that happened. It never changes afterwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub source: AccountId,
    pub destination: AccountId,
    pub amount: i64,
    /// The transfer that this one undoes, if any.
    pub reverses: Option<TransferId>,
}

/// The kind of account that a caller asks for. The owner is always the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedKind {
    Customer,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    OpenAccount {
        kind: RequestedKind,
        currency: Currency,
    },
    PostTransfer {
        source: AccountId,
        destination: AccountId,
        amount: i64,
    },
    ReverseTransfer {
        transfer: TransferId,
    },
}

/// What an accepted command did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    AccountOpened {
        id: AccountId,
        kind: AccountKind,
        currency: Currency,
    },
    TransferPosted {
        id: TransferId,
        transfer: Transfer,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    Forbidden,
    KeyConflict,
    AmountNotPositive,
    SameAccount,
    AccountNotFound,
    CurrencyMismatch,
    TransferNotFound,
    IsReversal,
    AlreadyReversed,
    InsufficientFunds,
    Overflow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub actor: Actor,
    /// Two callers can use the same key independently.
    pub key: IdempotencyKey,
    pub command: Command,
}

/// An accepted command and its result, kept to answer retries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub command: Command,
    pub event: Event,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn currency_is_three_uppercase_letters() {
        assert_eq!(Currency::parse("EUR").unwrap().as_str(), "EUR");
        for raw in ["", "EU", "EURO", "eur", "E1R", "€"] {
            assert_eq!(Currency::parse(raw), Err(InvalidCurrency), "{raw:?}");
        }
    }

    #[test]
    fn key_is_short_visible_ascii() {
        let longest = "k".repeat(255);
        assert_eq!(IdempotencyKey::parse(&longest).unwrap().as_str(), longest);
        for raw in ["", "a b", "a\n", "é", &"k".repeat(256)] {
            assert_eq!(IdempotencyKey::parse(raw), Err(InvalidKey), "{raw:?}");
        }
    }
}
