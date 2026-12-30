import Ledger.Execute

/-! Example sequences. The build fails when one does not evaluate as expected. -/

namespace Ledger.Examples

def ana := Actor.user 1
def bob := Actor.user 2
def admin := Actor.operator 1

/-- Runs commands with a fresh key each, returning every result and the final state. -/
def runAll (commands : List (Actor × Command)) : State × List (Except Error Event) :=
  commands.zipIdx.foldl (init := (.empty, [])) fun (state, results) ((actor, command), i) =>
    let (state, result) := execute state ⟨actor, toString i, command⟩
    (state, results ++ [result])

def balances (state : State) : List Int := state.accounts.map (·.balance)

def lastError (commands : List (Actor × Command)) : Option Error :=
  match (runAll commands).2.getLast? with
  | some (.error error) => some error
  | _ => none

/-- Account 0 is the bank's, 1 is Ana's with 100, 2 is Bob's. -/
def setup : List (Actor × Command) :=
  [ (admin, .openAccount .system "EUR"), (ana, .openAccount .customer "EUR"),
    (bob, .openAccount .customer "EUR"), (admin, .postTransfer 0 1 100) ]

def anaPaysBob := setup ++ [(ana, .postTransfer 1 2 100)]
def bobSpends := anaPaysBob ++ [(bob, .postTransfer 2 1 80)]
def undone := anaPaysBob ++ [(admin, .reverseTransfer 1)]

#guard balances (runAll setup).1 = [-100, 100, 0]
#guard balances (runAll anaPaysBob).1 = [-100, 0, 100]
#guard balances (runAll undone).1 = [-100, 100, 0]

-- Bob no longer has the money, so the reversal waits.
#guard lastError (bobSpends ++ [(admin, .reverseTransfer 1)]) = some .insufficientFunds

#guard lastError (undone ++ [(admin, .reverseTransfer 1)]) = some .alreadyReversed
#guard lastError (undone ++ [(admin, .reverseTransfer 2)]) = some .isReversal
#guard lastError (setup ++ [(admin, .reverseTransfer 9)]) = some .transferNotFound
#guard lastError (anaPaysBob ++ [(ana, .reverseTransfer 1)]) = some .forbidden
#guard lastError (setup ++ [(ana, .postTransfer 1 2 101)]) = some .insufficientFunds
#guard lastError (setup ++ [(ana, .postTransfer 1 2 0)]) = some .amountNotPositive
#guard lastError (setup ++ [(ana, .postTransfer 1 1 5)]) = some .sameAccount
#guard lastError (setup ++ [(ana, .postTransfer 1 9 5)]) = some .accountNotFound
#guard lastError (setup ++ [(bob, .postTransfer 1 2 5)]) = some .accountNotFound
#guard lastError (setup ++ [(ana, .postTransfer 1 0 5)]) = some .accountNotFound
-- The answer must not depend on what Ana has.
#guard lastError (setup ++ [(bob, .postTransfer 1 2 101)]) = some .accountNotFound
#guard lastError (setup ++ [(bob, .openAccount .customer "USD"), (bob, .postTransfer 1 3 5)])
  = some .accountNotFound
#guard lastError (setup ++ [(admin, .postTransfer 1 2 5)]) = some .forbidden
#guard lastError (setup ++ [(ana, .openAccount .system "EUR")]) = some .forbidden
#guard lastError (setup ++ [(admin, .openAccount .customer "EUR")]) = some .forbidden
#guard lastError (setup ++ [(ana, .openAccount .customer "USD"), (ana, .postTransfer 1 3 5)])
  = some .currencyMismatch
#guard lastError (setup ++ [(admin, .postTransfer 0 1 maxBalance)]) = some .overflow

#guard minBalance = -2 ^ 63 ∧ maxBalance = 2 ^ 63 - 1

-- Two callers can use the same key.
#guard
  let (state, _) := execute .empty ⟨ana, "k", .openAccount .customer "EUR"⟩
  let (state, result) := execute state ⟨bob, "k", .openAccount .customer "EUR"⟩
  state.accounts.length = 2 ∧ result matches .ok (.accountOpened 1 (.customer 2) "EUR")

-- A rejected command is not remembered, so its key still works.
#guard
  let state := (runAll setup).1
  let (state, first) := execute state ⟨bob, "k", .postTransfer 2 1 5⟩
  let (_, second) := execute state ⟨bob, "k", .openAccount .customer "USD"⟩
  first matches .error .insufficientFunds ∧ second matches .ok _

-- A retry returns the first result, and another command under that key conflicts.
#guard
  let state := (runAll setup).1
  let request : Request := ⟨ana, "retry", .postTransfer 1 2 30⟩
  let (after, first) := execute state request
  let (again, second) := execute after request
  let (_, conflict) := execute after { request with command := .postTransfer 1 2 31 }
  first matches .ok _ ∧ second matches .ok _ ∧ again = after
    ∧ balances after = [-100, 70, 30] ∧ conflict matches .error .keyConflict

end Ledger.Examples
