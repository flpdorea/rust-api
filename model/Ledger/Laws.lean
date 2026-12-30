import Ledger.Execute

/-!
# The laws of the ledger

This file says what must be true. `Ledger/Proofs.lean` proves it. Changing this
file, or `Basic.lean` and `Execute.lean` that it builds on, changes what is
guaranteed, so it needs the owner's approval.
-/

namespace Ledger

/-! ## Words used by the laws -/

/-- A state that some sequence of requests produces, starting from nothing. -/
def Reachable (state : State) : Prop :=
  ∃ requests, state = executeAll .empty requests

/-- The sum of all balances in one currency. -/
def State.total (state : State) (currency : Currency) : Int :=
  ((state.accounts.filter (·.currency = currency)).map (·.balance)).sum

/--
The only difference between the two lists of accounts is that `amount` left
`source` and arrived at `destination`.
-/
def Moved (before after : List Account) (source destination : AccountId) (amount : Int) : Prop :=
  ∀ id : AccountId, after[id]? = before[id]?.map fun account =>
    { account with
      balance := account.balance
        - (if id = source then amount else 0)
        + (if id = destination then amount else 0) }

/-- `amount` can leave `source` and arrive at `destination` within the limits. -/
def FundsAllow (source destination : Account) (amount : Int) : Prop :=
  (source.kind = .system ∨ amount ≤ source.balance)
  ∧ minBalance ≤ source.balance - amount
  ∧ destination.balance + amount ≤ maxBalance

/-- The spec's conditions for accepting a new command: none for rejection holds. -/
def Acceptable (state : State) (actor : Actor) : Command → Prop
  | .openAccount kind _ =>
      -- Users open customer accounts and operators open system accounts.
      (∃ id, actor = .user id ∧ kind = .customer)
      ∨ (∃ id, actor = .operator id ∧ kind = .system)
  | .postTransfer source destination amount =>
      0 < amount ∧ source ≠ destination
      ∧ ∃ a b, state.accounts[source]? = some a ∧ state.accounts[destination]? = some b
        ∧ a.currency = b.currency
        -- Money goes to a customer, from the user's own account or, for an
        -- operator, from a system account.
        ∧ (∃ owner, b.kind = .customer owner)
        ∧ ((∃ id, actor = .user id ∧ a.kind = .customer id)
          ∨ (∃ id, actor = .operator id ∧ a.kind = .system))
        ∧ FundsAllow a b amount
  | .reverseTransfer id =>
      (∃ operator, actor = .operator operator)
      ∧ ∃ original, state.transfers[id]? = some original
        ∧ original.reverses = none
        ∧ (∀ transfer ∈ state.transfers, transfer.reverses ≠ some id)
        ∧ ∃ a b, state.accounts[original.destination]? = some a
          ∧ state.accounts[original.source]? = some b
          ∧ FundsAllow a b original.amount

/-- What a new command must do once it is accepted. -/
def HasEffect (before after : State) (actor : Actor) (event : Event) : Command → Prop
  | .openAccount _ currency =>
      ∃ kind, (kind = match actor with | .user id => .customer id | .operator _ => .system)
        ∧ event = .accountOpened before.accounts.length kind currency
        ∧ after.accounts = before.accounts ++ [⟨kind, currency, 0⟩]
        ∧ after.transfers = before.transfers
  | .postTransfer source destination amount =>
      event = .transferPosted before.transfers.length ⟨source, destination, amount, none⟩
      ∧ after.transfers = before.transfers ++ [⟨source, destination, amount, none⟩]
      ∧ Moved before.accounts after.accounts source destination amount
  | .reverseTransfer id =>
      ∃ original undo, before.transfers[id]? = some original
        ∧ undo = ⟨original.destination, original.source, original.amount, some id⟩
        ∧ event = .transferPosted before.transfers.length undo
        ∧ after.transfers = before.transfers ++ [undo]
        ∧ Moved before.accounts after.accounts original.destination original.source original.amount

/-! ## The laws -/

/-- **Law 1.** For each currency, the sum of all account balances is zero. -/
def BalancesSumToZero : Prop :=
  ∀ state, Reachable state → ∀ currency, state.total currency = 0

/-- **Law 2.** A customer account balance is never negative. -/
def CustomersNeverNegative : Prop :=
  ∀ state, Reachable state →
    ∀ account ∈ state.accounts, account.kind ≠ .system → 0 ≤ account.balance

/-- **Law 3.** A rejected command does not change the state. -/
def RejectionChangesNothing : Prop :=
  ∀ state request error,
    (execute state request).2 = .error error → (execute state request).1 = state

/--
**Law 4.** Retrying an accepted command returns the original result and does not
change the state, no matter what happened in between.
-/
def RetryChangesNothing : Prop :=
  ∀ state request event between,
    (execute state request).2 = .ok event →
      let later := executeAll (execute state request).1 between
      execute later request = (later, .ok event)

/--
**Law 5.** A customer account balance decreases only when its owner sends a
transfer from it, or an operator reverses a transfer that it received. No request
removes an account or changes its owner or currency. This is about reachable
states, because an impossible one could hold a transfer with a negative amount.
-/
def OnlyOwnerOrReversalDebits : Prop :=
  ∀ state, Reachable state →
    ∀ request (id : AccountId) before, state.accounts[id]? = some before →
    ∃ after, (execute state request).1.accounts[id]? = some after
      ∧ after.kind = before.kind
      ∧ after.currency = before.currency
      ∧ ∀ owner, before.kind = .customer owner → after.balance < before.balance →
          (request.actor = .user owner
            ∧ ∃ destination amount, request.command = .postTransfer id destination amount)
          ∨ (∃ operator transfer original, request.actor = .operator operator
            ∧ request.command = .reverseTransfer transfer
            ∧ state.transfers[transfer]? = some original
            ∧ original.destination = id)

/--
**Law 6.** A reversal moves exactly the original amount in the opposite
direction. A transfer is reversed at most once, and a reversal is never reversed.
This is about reachable states, because an impossible one could already hold two
reversals of one transfer.
-/
def ReversalsAreExactAndUnique : Prop :=
  ∀ state, Reachable state →
    ∀ (i : TransferId) undo id, state.transfers[i]? = some undo → undo.reverses = some id →
      (∃ original, state.transfers[id]? = some original
        ∧ original.reverses = none
        ∧ undo.source = original.destination
        ∧ undo.destination = original.source
        ∧ undo.amount = original.amount)
      ∧ ∀ (j : TransferId) other, state.transfers[j]? = some other →
          other.reverses = some id → j = i

/--
**Law 7.** A new command succeeds exactly when none of the rejection conditions
holds, and it then does exactly what was asked. A key already used for another
command is a conflict.
-/
def AcceptsExactlyValidCommands : Prop :=
  ∀ state request,
    (state.findRecord request = none →
      ((∃ event, (execute state request).2 = .ok event)
          ↔ Acceptable state request.actor request.command)
      ∧ ∀ event, (execute state request).2 = .ok event →
          HasEffect state (execute state request).1 request.actor event request.command)
    ∧ ∀ record, state.findRecord request = some record →
        record.request.command ≠ request.command →
          (execute state request).2 = .error .keyConflict

/--
**Law 8.** Keys are scoped to the caller, and only accepted commands are
remembered. An answer from memory was stored for this caller and this key, and
accepting a new command stores that command and nothing else.

Law 7 leans on this one. Without it, a ledger could claim to remember every
request, answer "accepted" and never do anything.
-/
def RemembersExactlyAcceptedCommands : Prop :=
  (∀ (state : State) request record, state.findRecord request = some record →
    record ∈ state.records
    ∧ record.request.actor = request.actor
    ∧ record.request.key = request.key)
  ∧ ∀ (state : State) request event, state.findRecord request = none →
      (execute state request).2 = .ok event →
        (execute state request).1.records = state.records ++ [⟨request, event⟩]

/--
**Law 9.** A user cannot tell an account they may not use from a missing one.
Sending from an account that is not theirs, or to a system account, gives
"account not found" whatever the balance and currency are.
-/
def HiddenAccountsLookMissing : Prop :=
  ∀ (state : State) id key (source destination : AccountId) amount,
    let request : Request := ⟨.user id, key, .postTransfer source destination amount⟩
    state.findRecord request = none → 0 < amount → source ≠ destination →
      ((∃ account, state.accounts[source]? = some account ∧ account.kind ≠ .customer id)
        ∨ (∃ account, state.accounts[destination]? = some account ∧ account.kind = .system)) →
      (execute state request).2 = .error .accountNotFound

/-- Every law. The build needs a proof of this, so no law can be left out. -/
def AllLaws : Prop :=
  BalancesSumToZero
  ∧ CustomersNeverNegative
  ∧ RejectionChangesNothing
  ∧ RetryChangesNothing
  ∧ OnlyOwnerOrReversalDebits
  ∧ ReversalsAreExactAndUnique
  ∧ AcceptsExactlyValidCommands
  ∧ RemembersExactlyAcceptedCommands
  ∧ HiddenAccountsLookMissing

end Ledger
