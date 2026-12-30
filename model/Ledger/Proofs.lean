import Ledger.Laws

/-!
Proofs of the laws in `Ledger/Laws.lean`. Lean checks them, so a reader only has
to trust the statements there.
-/

namespace Ledger

/-! ## Moving money -/

theorem moveError_eq_none {a b : Account} {amount : Int} :
    moveError a b amount = none ↔ FundsAllow a b amount := by
  unfold moveError FundsAllow
  by_cases hk : a.kind = .system <;> simp only [hk] <;> (repeat' split) <;> simp_all <;>
    first | omega | (intros; omega)

theorem getElem?_addToBalance (accounts : List Account) (target id : Nat) (amount : Int) :
    (addToBalance accounts target amount)[id]? = accounts[id]?.map fun account =>
      { account with balance := account.balance + if id = target then amount else 0 } := by
  unfold addToBalance
  rw [List.getElem?_modify]
  by_cases h : target = id
  · subst h
    cases accounts[target]? <;> simp
  · have h' : ¬id = target := fun e => h e.symm
    cases accounts[id]? <;> simp [h, h']

theorem moved_addToBalance (accounts : List Account) (source destination : Nat) (amount : Int) :
    Moved accounts (addToBalance (addToBalance accounts source (-amount)) destination amount)
      source destination amount := by
  intro id
  rw [getElem?_addToBalance, getElem?_addToBalance]
  cases accounts[id]? <;> grind

/-! ## Totals -/

/-- What an account adds to the total of a currency. -/
def share (currency : Currency) (account : Account) : Int :=
  if account.currency = currency then account.balance else 0

def sumShares (currency : Currency) : List Account → Int
  | [] => 0
  | account :: rest => share currency account + sumShares currency rest

theorem total_eq_sumShares (state : State) (currency : Currency) :
    state.total currency = sumShares currency state.accounts := by
  unfold State.total
  induction state.accounts with
  | nil => rfl
  | cons account rest ih =>
      by_cases h : account.currency = currency <;> simp [h, sumShares, share, ih]

theorem sumShares_append (currency : Currency) (xs ys : List Account) :
    sumShares currency (xs ++ ys) = sumShares currency xs + sumShares currency ys := by
  induction xs with
  | nil => simp [sumShares]
  | cons x xs ih => simp only [List.cons_append, sumShares, ih]; omega

theorem sumShares_addToBalance (currency : Currency) (amount : Int) :
    ∀ (accounts : List Account) (id : Nat) (account : Account), accounts[id]? = some account →
      sumShares currency (addToBalance accounts id amount)
        = sumShares currency accounts + if account.currency = currency then amount else 0 := by
  intro accounts
  induction accounts with
  | nil => simp
  | cons first rest ih =>
      intro id account h
      cases id with
      | zero =>
          simp at h
          subst h
          simp only [addToBalance, List.modify_zero_cons, sumShares, share]
          split <;> omega
      | succ id =>
          simp at h
          have := ih id account h
          simp only [addToBalance, List.modify_succ_cons, sumShares] at this ⊢
          omega

/-! ## What `execute` does with a new command -/

theorem decideCommand_ok_iff (state : State) (actor : Actor) (command : Command) :
    (∃ event, decideCommand state actor command = .ok event)
      ↔ Acceptable state actor command := by
  cases command with
  | openAccount kind currency => cases actor <;> cases kind <;> simp [decideCommand, Acceptable]
  | postTransfer source destination amount =>
      simp only [decideCommand, Acceptable]
      by_cases h1 : amount ≤ 0
      · simp [h1]; omega
      by_cases h2 : source = destination
      · simp [h1, h2]
      cases ha : state.accounts[source]? with
      | none => simp [h1, h2]
      | some a =>
          cases hb : state.accounts[destination]? with
          | none => simp [h1, h2]
          | some b =>
              have hm := @moveError_eq_none a b amount
              have h1' : 0 < amount := by omega
              simp only [h1, h2, ite_false]
              simp only [Option.some.injEq]
              cases actor <;> cases hk : a.kind <;> cases hl : b.kind <;>
                simp only [sendError] <;> (repeat' split) <;> simp_all <;> grind
  | reverseTransfer id =>
      simp only [decideCommand, Acceptable]
      cases actor with
      | user => simp
      | operator op =>
          cases ho : state.transfers[id]? with
          | none => simp
          | some original =>
              cases ha : state.accounts[original.destination]? with
              | none => grind
              | some a =>
                  cases hb : state.accounts[original.source]? with
                  | none => grind
                  | some b =>
                      have hm := @moveError_eq_none a b original.amount
                      simp only [Option.some.injEq, exists_eq_left', ha, hb]
                      by_cases h1 : original.reverses = none
                      · by_cases h2 : ∃ t ∈ state.transfers, t.reverses = some id
                        · obtain ⟨t, mem, ht⟩ := h2
                          have : state.transfers.any (·.reverses = some id) = true := by
                            simp only [List.any_eq_true, decide_eq_true_eq]
                            exact ⟨t, mem, ht⟩
                          simp only [h1, this]
                          simp
                          intro none
                          exact absurd ht (none t mem)
                        · have : state.transfers.any (·.reverses = some id) = false := by
                            simp only [List.any_eq_false, decide_eq_true_eq]
                            exact fun t mem ht => h2 ⟨t, mem, ht⟩
                          have fresh : ∀ t ∈ state.transfers, t.reverses ≠ some id :=
                            fun t mem ht => h2 ⟨t, mem, ht⟩
                          simp only [h1, this]
                          cases hv : moveError a b original.amount with
                          | none => simp; exact ⟨fresh, hm.1 hv⟩
                          | some error =>
                              simp
                              exact fun _ funds => by simp [hm.2 funds] at hv
                      · simp [h1]

theorem decideCommand_effect {state : State} {request : Request} {event : Event}
    (h : decideCommand state request.actor request.command = .ok event) :
    HasEffect state (applyEvent state request event) request.actor event request.command := by
  obtain ⟨actor, key, command⟩ := request
  simp only at h ⊢
  cases command with
  | openAccount kind currency =>
      cases actor <;> cases kind <;> simp [decideCommand] at h <;> subst h <;>
        simp [HasEffect, applyEvent]
  | postTransfer source destination amount =>
      have : event = .transferPosted state.transfers.length
          ⟨source, destination, amount, none⟩ := by
        simp only [decideCommand] at h
        grind
      subst this
      exact ⟨rfl, rfl, moved_addToBalance _ _ _ _⟩
  | reverseTransfer id =>
      have : ∃ original, state.transfers[id]? = some original
          ∧ event = .transferPosted state.transfers.length
            ⟨original.destination, original.source, original.amount, some id⟩ := by
        simp only [decideCommand] at h
        grind
      obtain ⟨original, ho, rfl⟩ := this
      exact ⟨original, _, ho, rfl, rfl, rfl, moved_addToBalance _ _ _ _⟩

/-- A request either leaves the state alone or applies one newly decided event. -/
theorem execute_cases (state : State) (request : Request) :
    (execute state request).1 = state
    ∨ ∃ event, decideCommand state request.actor request.command = .ok event
        ∧ execute state request = (applyEvent state request event, .ok event) := by
  unfold execute
  grind

/-! ## What stays true in every reachable state -/

theorem getElem?_concat {α : Type} {xs : List α} {last x : α} {i : Nat}
    (h : (xs ++ [last])[i]? = some x) : xs[i]? = some x ∨ (i = xs.length ∧ x = last) := by
  rw [List.getElem?_append] at h
  split at h
  · exact .inl h
  · right
    have : i - xs.length = 0 := by
      have := (List.getElem?_eq_some_iff.1 h).1
      simp at this
      omega
    simp only [this, List.getElem?_cons_zero, Option.some.injEq] at h
    exact ⟨by omega, h.symm⟩

structure Invariant (state : State) : Prop where
  total : ∀ currency, sumShares currency state.accounts = 0
  customers : ∀ (id : Nat) account, state.accounts[id]? = some account →
    account.kind ≠ .system → 0 ≤ account.balance
  bounds : ∀ (id : Nat) account, state.accounts[id]? = some account →
    minBalance ≤ account.balance ∧ account.balance ≤ maxBalance
  parties : ∀ (id : Nat) transfer, state.transfers[id]? = some transfer →
    0 < transfer.amount ∧ transfer.source ≠ transfer.destination
    ∧ ∃ a b, state.accounts[transfer.source]? = some a
      ∧ state.accounts[transfer.destination]? = some b ∧ a.currency = b.currency
  reversals : ∀ (i : Nat) undo id, state.transfers[i]? = some undo → undo.reverses = some id →
    (∃ original, state.transfers[id]? = some original
      ∧ original.reverses = none
      ∧ undo.source = original.destination
      ∧ undo.destination = original.source
      ∧ undo.amount = original.amount)
    ∧ ∀ (j : Nat) other, state.transfers[j]? = some other → other.reverses = some id → j = i

theorem invariant_empty : Invariant .empty := by
  constructor <;> simp [State.empty, sumShares]

/-- Opening an account keeps the invariant. -/
theorem invariant_open {state : State} (inv : Invariant state) (kind : AccountKind)
    (currency : Currency) (records : List Record) :
    Invariant { state with accounts := state.accounts ++ [⟨kind, currency, 0⟩], records } := by
  have old : ∀ (id : Nat) account, state.accounts[id]? = some account →
      (state.accounts ++ [⟨kind, currency, 0⟩])[id]? = some account := by grind
  constructor
  · intro c
    simp [sumShares_append, inv.total c, sumShares, share]
  · have := inv.customers
    grind
  · have := inv.bounds
    simp only [minBalance, maxBalance] at *
    grind
  · intro id transfer h
    obtain ⟨h1, h2, a, b, ha, hb, hc⟩ := inv.parties id transfer h
    exact ⟨h1, h2, a, b, old _ _ ha, old _ _ hb, hc⟩
  · exact inv.reversals

/-- Posting a transfer between two suitable accounts keeps the invariant. -/
theorem invariant_transfer {state : State} (inv : Invariant state) (transfer : Transfer)
    (records : List Record) {a b : Account}
    (positive : 0 < transfer.amount) (distinct : transfer.source ≠ transfer.destination)
    (ha : state.accounts[transfer.source]? = some a)
    (hb : state.accounts[transfer.destination]? = some b)
    (currency : a.currency = b.currency) (funds : FundsAllow a b transfer.amount)
    (reversal : ∀ id, transfer.reverses = some id →
      (∃ original, state.transfers[id]? = some original
        ∧ original.reverses = none
        ∧ transfer.source = original.destination
        ∧ transfer.destination = original.source
        ∧ transfer.amount = original.amount)
      ∧ ∀ other ∈ state.transfers, other.reverses ≠ some id) :
    Invariant
      { accounts :=
          addToBalance (addToBalance state.accounts transfer.source (-transfer.amount))
            transfer.destination transfer.amount
        transfers := state.transfers ++ [transfer]
        records } := by
  have moved := moved_addToBalance state.accounts transfer.source transfer.destination
    transfer.amount
  constructor
  · intro c
    have hb' : (addToBalance state.accounts transfer.source (-transfer.amount))[
        transfer.destination]? = some b := by
      have h : ¬transfer.destination = transfer.source := fun e => distinct e.symm
      rw [getElem?_addToBalance, hb]
      simp [h]
    simp only
    rw [sumShares_addToBalance c _ _ _ _ hb', sumShares_addToBalance c _ _ _ _ ha, inv.total c,
      currency]
    split <;> omega
  · intro id account h hk
    simp only at h
    rw [moved id] at h
    cases hs : state.accounts[id]? with
    | none => simp [hs] at h
    | some old =>
        simp only [hs, Option.map_some, Option.some.injEq] at h
        subst h
        have := inv.customers id old hs hk
        simp only
        by_cases h1 : id = transfer.source
        · have h2 : ¬id = transfer.destination := fun e => distinct (h1.symm.trans e)
          obtain rfl : old = a := by rw [h1, ha] at hs; exact (Option.some.inj hs).symm
          have : transfer.amount ≤ old.balance := funds.1.resolve_left hk
          rw [ite_eq_left h1, ite_eq_right h2]
          omega
        · rw [ite_eq_right h1]
          split <;> omega
  · intro id account h
    simp only at h
    rw [moved id] at h
    cases hs : state.accounts[id]? with
    | none => simp [hs] at h
    | some old =>
        have := inv.bounds id old hs
        have hsrc : id = transfer.source → old = a := by grind
        have hdst : id = transfer.destination → old = b := by grind
        obtain ⟨-, low, high⟩ := funds
        simp only [hs, Option.map_some, Option.some.injEq] at h
        subst h
        simp only [minBalance, maxBalance] at *
        by_cases h1 : id = transfer.source
        · have h2 : ¬id = transfer.destination := fun e => distinct (h1.symm.trans e)
          obtain rfl := hsrc h1
          rw [ite_eq_left h1, ite_eq_right h2]
          omega
        · by_cases h2 : id = transfer.destination
          · obtain rfl := hdst h2
            rw [ite_eq_right h1, ite_eq_left h2]
            omega
          · rw [ite_eq_right h1, ite_eq_right h2]
            omega
  · intro id other h
    have : ∃ x y, state.accounts[other.source]? = some x
        ∧ state.accounts[other.destination]? = some y ∧ x.currency = y.currency
        ∧ 0 < other.amount ∧ other.source ≠ other.destination := by
      rcases getElem?_concat h with old | ⟨-, rfl⟩
      · obtain ⟨h1, h2, x, y, hx, hy, hc⟩ := inv.parties id other old
        exact ⟨x, y, hx, hy, hc, h1, h2⟩
      · exact ⟨a, b, ha, hb, currency, positive, distinct⟩
    obtain ⟨x, y, hx, hy, hc, h1, h2⟩ := this
    refine ⟨h1, h2, ?_⟩
    simp only
    rw [moved, moved, hx, hy]
    exact ⟨_, _, rfl, rfl, hc⟩
  · intro i undo id h hr
    have old := inv.reversals
    simp only at h ⊢
    have mem : ∀ (j : Nat) other, state.transfers[j]? = some other → other ∈ state.transfers :=
      fun j other h => List.mem_of_getElem? h
    constructor
    · grind
    · intro j other hj ho
      grind

theorem invariant_execute {state : State} (inv : Invariant state) (request : Request) :
    Invariant (execute state request).1 := by
  rcases execute_cases state request with h | ⟨event, hd, h⟩
  · rw [h]; exact inv
  rw [h]
  have ok := (decideCommand_ok_iff state request.actor request.command).1 ⟨event, hd⟩
  have effect := decideCommand_effect hd
  cases hc : request.command with
  | openAccount kind currency =>
      rw [hc] at effect
      obtain ⟨kind, -, rfl, -⟩ := effect
      exact invariant_open inv ..
  | postTransfer source destination amount =>
      rw [hc] at effect ok
      obtain ⟨rfl, -⟩ := effect
      obtain ⟨h1, h2, a, b, ha, hb, h3, -, -, h4⟩ := ok
      exact invariant_transfer inv _ _ h1 h2 ha hb h3 h4 (by simp)
  | reverseTransfer id =>
      rw [hc] at effect ok
      obtain ⟨original, _, ho, rfl, rfl, -⟩ := effect
      obtain ⟨-, original', ho', h1, h2, a, b, ha, hb, h3⟩ := ok
      obtain rfl : original = original' := by simpa [ho] using ho'
      obtain ⟨p1, p2, x, y, hx, hy, p3⟩ := inv.parties id original ho
      have : a.currency = b.currency := by grind
      exact invariant_transfer inv _ _ p1 (Ne.symm p2) ha hb this h3
        (by intro id' h; obtain rfl : id = id' := by simpa using h
            exact ⟨⟨original, ho, h1, rfl, rfl, rfl⟩, h2⟩)

theorem invariant_executeAll (requests : List Request) :
    ∀ state, Invariant state → Invariant (executeAll state requests) := by
  induction requests with
  | nil => exact fun _ inv => inv
  | cons request rest ih => exact fun state inv => ih _ (invariant_execute inv request)

theorem Reachable.invariant {state : State} (h : Reachable state) : Invariant state := by
  obtain ⟨requests, rfl⟩ := h
  exact invariant_executeAll requests _ invariant_empty

/-- Every balance in a reachable state fits a signed 64-bit integer. -/
theorem balances_fit {state : State} (h : Reachable state) :
    ∀ account ∈ state.accounts, minBalance ≤ account.balance ∧ account.balance ≤ maxBalance := by
  intro account mem
  obtain ⟨id, hid⟩ := List.mem_iff_getElem?.1 mem
  exact h.invariant.bounds id account hid

/-! ## Retries -/

theorem findRecord_execute {state : State} {request : Request} {record : Record}
    (h : state.findRecord request = some record) (other : Request) :
    (execute state other).1.findRecord request = some record := by
  rcases execute_cases state other with same | ⟨event, -, new⟩
  · rw [same]; exact h
  · rw [new]
    unfold State.findRecord at h ⊢
    cases event <;> simp only [applyEvent] <;> rw [List.find?_append, h] <;> rfl

theorem findRecord_executeAll {request : Request} {record : Record} (requests : List Request) :
    ∀ state : State, state.findRecord request = some record →
      (executeAll state requests).findRecord request = some record := by
  induction requests with
  | nil => exact fun _ h => h
  | cons other rest ih => exact fun state h => ih _ (findRecord_execute h other)

/-- An accepted request leaves a record that answers its retries. -/
theorem findRecord_of_accepted {state : State} {request : Request} {event : Event}
    (h : (execute state request).2 = .ok event) :
    ∃ record, (execute state request).1.findRecord request = some record
      ∧ record.request.command = request.command ∧ record.event = event := by
  cases hf : state.findRecord request with
  | some record =>
      refine ⟨record, findRecord_execute hf request, ?_⟩
      simp only [execute, hf] at h
      grind
  | none =>
      cases hd : decideCommand state request.actor request.command with
      | error error => simp [execute, hf, hd] at h
      | ok new =>
          obtain rfl : new = event := by simpa [execute, hf, hd] using h
          refine ⟨⟨request, new⟩, ?_, rfl, rfl⟩
          simp only [execute, hf, hd]
          unfold State.findRecord at hf ⊢
          cases new <;> simp only [applyEvent] <;> rw [List.find?_append, hf] <;> simp

/-! ## The laws -/

theorem balancesSumToZero : BalancesSumToZero := by
  intro state h currency
  rw [total_eq_sumShares]
  exact h.invariant.total currency

theorem customersNeverNegative : CustomersNeverNegative := by
  intro state h account mem kind
  obtain ⟨id, hid⟩ := List.mem_iff_getElem?.1 mem
  exact h.invariant.customers id account hid kind

theorem rejectionChangesNothing : RejectionChangesNothing := by
  intro state request error h
  rcases execute_cases state request with same | ⟨event, -, new⟩
  · exact same
  · simp [new] at h

theorem retryChangesNothing : RetryChangesNothing := by
  intro state request event between h
  obtain ⟨record, found, hc, he⟩ := findRecord_of_accepted h
  have := findRecord_executeAll between _ found
  simp only
  rw [execute, this]
  simp [hc, he]

theorem onlyOwnerOrReversalDebits : OnlyOwnerOrReversalDebits := by
  intro state reachable request id before hid
  rcases execute_cases state request with same | ⟨event, hd, new⟩
  · exact ⟨before, by rw [same]; exact hid, rfl, rfl, by intros; omega⟩
  rw [new]
  have ok := (decideCommand_ok_iff state request.actor request.command).1 ⟨event, hd⟩
  have effect := decideCommand_effect hd
  cases hc : request.command with
  | openAccount kind currency =>
      rw [hc] at effect
      obtain ⟨_, -, -, accounts, -⟩ := effect
      exact ⟨before, by rw [accounts]; grind, rfl, rfl, by intros; omega⟩
  | postTransfer source destination amount =>
      rw [hc] at effect ok
      obtain ⟨-, -, moved⟩ := effect
      obtain ⟨positive, distinct, a, b, ha, hb, -, -, sender, -⟩ := ok
      refine ⟨_, (moved id).trans (congrArg _ hid), rfl, rfl, ?_⟩
      intro owner hk less
      left
      simp only at less
      have : id = source := by grind
      subst this
      obtain rfl : before = a := by simpa [hid] using ha
      refine ⟨?_, destination, amount, rfl⟩
      grind
  | reverseTransfer transfer =>
      rw [hc] at effect ok
      obtain ⟨original, _, ho, -, -, -, moved⟩ := effect
      obtain ⟨⟨operator, hop⟩, original', ho', -, -, a, b, ha, hb, funds⟩ := ok
      refine ⟨_, (moved id).trans (congrArg _ hid), rfl, rfl, ?_⟩
      intro owner hk less
      right
      refine ⟨operator, transfer, original, hop, rfl, ho, ?_⟩
      have positive := (reachable.invariant.parties transfer original ho).1
      simp only at less
      grind

theorem reversalsAreExactAndUnique : ReversalsAreExactAndUnique := by
  intro state h
  exact h.invariant.reversals

theorem acceptsExactlyValidCommands : AcceptsExactlyValidCommands := by
  intro state request
  refine ⟨fun fresh => ?_, fun record found different => ?_⟩
  · rw [← decideCommand_ok_iff]
    cases hd : decideCommand state request.actor request.command with
    | error error => simp [execute, fresh, hd]
    | ok event =>
        have effect := decideCommand_effect hd
        simp only [execute, fresh, hd]
        grind
  · simp [execute, found, different]

theorem remembersExactlyAcceptedCommands : RemembersExactlyAcceptedCommands := by
  constructor
  · intro state request record h
    unfold State.findRecord at h
    have matched := List.find?_some h
    simp only [decide_eq_true_eq] at matched
    exact ⟨List.mem_of_find?_eq_some h, matched⟩
  · intro state request event fresh h
    cases hd : decideCommand state request.actor request.command with
    | error error => simp [execute, fresh, hd] at h
    | ok new =>
        obtain rfl : new = event := by simpa [execute, fresh, hd] using h
        simp only [execute, fresh, hd]
        cases new <;> rfl

theorem hiddenAccountsLookMissing : HiddenAccountsLookMissing := by
  intro state id key source destination amount request fresh positive distinct hidden
  have h1 : ¬amount ≤ 0 := by omega
  have : decideCommand state (.user id) (.postTransfer source destination amount)
      = .error .accountNotFound := by
    simp only [decideCommand, h1, distinct, ite_false]
    cases ha : state.accounts[source]? with
    | none => rfl
    | some a =>
        cases hb : state.accounts[destination]? with
        | none => rfl
        | some b =>
            have : sendError (.user id) a.kind b.kind = some .accountNotFound := by
              simp only [ha, hb, Option.some.injEq, exists_eq_left'] at hidden
              cases hk : a.kind <;> cases hl : b.kind <;> simp_all [sendError]
            simp only [this]
  simp only [execute, fresh, request, this]

theorem allLaws : AllLaws :=
  ⟨balancesSumToZero, customersNeverNegative, rejectionChangesNothing, retryChangesNothing,
    onlyOwnerOrReversalDebits, reversalsAreExactAndUnique, acceptsExactlyValidCommands,
    remembersExactlyAcceptedCommands, hiddenAccountsLookMissing⟩

end Ledger
