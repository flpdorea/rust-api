import Ledger.Basic

/-!
The behavior of the ledger. The Rust core implements the same functions, and
tests compare the two.
-/

namespace Ledger

/-- Why `amount` cannot move between two accounts, if it cannot. -/
def moveError (source destination : Account) (amount : Int) : Option Error :=
  if source.kind ≠ .system ∧ source.balance < amount then some .insufficientFunds
  else if source.balance - amount < minBalance then some .overflow
  else if maxBalance < destination.balance + amount then some .overflow
  else none

/--
Whether the actor may send from one account to the other.

A user learns nothing about accounts they could not use: both a source that
belongs to someone else and a system destination look like missing accounts.
-/
def sendError (actor : Actor) (source destination : AccountKind) : Option Error :=
  match actor, source, destination with
  | .user id, .customer owner, .customer _ =>
      if owner = id then none else some .accountNotFound
  | .user _, _, _ => some .accountNotFound
  | .operator _, .system, .customer _ => none
  | .operator _, _, _ => some .forbidden

/-- Decides a command that has not been seen before. Changes nothing. -/
def decideCommand (state : State) (actor : Actor) : Command → Except Error Event
  | .openAccount kind currency =>
      match actor, kind with
      | .user id, .customer =>
          .ok (.accountOpened state.accounts.length (.customer id) currency)
      | .operator _, .system =>
          .ok (.accountOpened state.accounts.length .system currency)
      | _, _ => .error .forbidden
  | .postTransfer source destination amount =>
      if amount ≤ 0 then .error .amountNotPositive
      else if source = destination then .error .sameAccount
      else
        match state.accounts[source]?, state.accounts[destination]? with
        | some a, some b =>
            match sendError actor a.kind b.kind with
            | some error => .error error
            | none =>
                if a.currency ≠ b.currency then .error .currencyMismatch
                else
                  match moveError a b amount with
                  | some error => .error error
                  | none =>
                      .ok (.transferPosted state.transfers.length
                        ⟨source, destination, amount, none⟩)
        | _, _ => .error .accountNotFound
  | .reverseTransfer id =>
      match actor with
      | .user _ => .error .forbidden
      | .operator _ =>
          match state.transfers[id]? with
          | none => .error .transferNotFound
          | some original =>
              if original.reverses ≠ none then .error .isReversal
              else if state.transfers.any (·.reverses = some id) then
                .error .alreadyReversed
              else
                match state.accounts[original.destination]?,
                    state.accounts[original.source]? with
                | some a, some b =>
                    match moveError a b original.amount with
                    | some error => .error error
                    | none =>
                        .ok (.transferPosted state.transfers.length
                          ⟨original.destination, original.source, original.amount, some id⟩)
                | _, _ => .error .accountNotFound

/-- Adds `amount`, which can be negative, to one account's balance. -/
def addToBalance (accounts : List Account) (id : AccountId) (amount : Int) : List Account :=
  accounts.modify id fun account => { account with balance := account.balance + amount }

/-- Applies an event to the state and remembers the request that caused it. -/
def applyEvent (state : State) (request : Request) (event : Event) : State :=
  let records := state.records ++ [⟨request, event⟩]
  match event with
  | .accountOpened _ kind currency =>
      { state with accounts := state.accounts ++ [⟨kind, currency, 0⟩], records }
  | .transferPosted _ transfer =>
      { accounts :=
          addToBalance (addToBalance state.accounts transfer.source (-transfer.amount))
            transfer.destination transfer.amount
        transfers := state.transfers ++ [transfer]
        records }

/-- The accepted request with the same caller and key, if any. -/
def State.findRecord (state : State) (request : Request) : Option Record :=
  state.records.find? fun record =>
    record.request.actor = request.actor ∧ record.request.key = request.key

/-- Runs one request: answers a retry, or decides and applies a new command. -/
def execute (state : State) (request : Request) : State × Except Error Event :=
  match state.findRecord request with
  | some record =>
      if record.request.command = request.command then (state, .ok record.event)
      else (state, .error .keyConflict)
  | none =>
      match decideCommand state request.actor request.command with
      | .error error => (state, .error error)
      | .ok event => (applyEvent state request event, .ok event)

/-- Runs requests in order and returns the final state. -/
def executeAll (state : State) (requests : List Request) : State :=
  requests.foldl (fun state request => (execute state request).1) state

end Ledger
