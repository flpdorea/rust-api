/-!
The data of the ledger: accounts, transfers, commands and their results.

Accounts and transfers are lists that only grow. An identifier is a position in
its list, so identifiers are assigned in order and never reused.
-/

namespace Ledger

abbrev UserId := Nat
abbrev OperatorId := Nat
abbrev AccountId := Nat
abbrev TransferId := Nat
abbrev Currency := String
abbrev Key := String

/-- Smallest balance that fits a signed 64-bit integer. -/
def minBalance : Int := -9223372036854775808

/-- Largest balance that fits a signed 64-bit integer. -/
def maxBalance : Int := 9223372036854775807

/-- Who sends a command. -/
inductive Actor where
  | user (id : UserId)
  | operator (id : OperatorId)
  deriving DecidableEq, Repr

/-- Customer accounts belong to a user. System accounts are where money enters. -/
inductive AccountKind where
  | customer (owner : UserId)
  | system
  deriving DecidableEq, Repr

structure Account where
  kind : AccountKind
  currency : Currency
  /-- In minor units, such as cents. -/
  balance : Int
  deriving DecidableEq, Repr

/-- A transfer that happened. It never changes afterwards. -/
structure Transfer where
  source : AccountId
  destination : AccountId
  amount : Int
  /-- The transfer that this one undoes, if any. -/
  reverses : Option TransferId
  deriving DecidableEq, Repr

/-- The kind of account that a caller asks for. The owner is always the caller. -/
inductive RequestedKind where
  | customer
  | system
  deriving DecidableEq, Repr

inductive Command where
  | openAccount (kind : RequestedKind) (currency : Currency)
  | postTransfer (source destination : AccountId) (amount : Int)
  | reverseTransfer (transfer : TransferId)
  deriving DecidableEq, Repr

/-- What an accepted command did. -/
inductive Event where
  | accountOpened (id : AccountId) (kind : AccountKind) (currency : Currency)
  | transferPosted (id : TransferId) (transfer : Transfer)
  deriving DecidableEq, Repr

inductive Error where
  | forbidden
  | keyConflict
  | amountNotPositive
  | sameAccount
  | accountNotFound
  | currencyMismatch
  | transferNotFound
  | isReversal
  | alreadyReversed
  | insufficientFunds
  | overflow
  deriving DecidableEq, Repr

structure Request where
  actor : Actor
  /-- Idempotency key. Two callers can use the same key independently. -/
  key : Key
  command : Command
  deriving DecidableEq, Repr

/-- An accepted request and its result, kept to answer retries. -/
structure Record where
  request : Request
  event : Event
  deriving DecidableEq, Repr

structure State where
  accounts : List Account
  transfers : List Transfer
  records : List Record
  deriving DecidableEq, Repr

def State.empty : State := ⟨[], [], []⟩

end Ledger
