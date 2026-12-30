import Ledger.Laws
import Ledger.Proofs

/-! Fails to compile when `Ledger.allLaws` is missing or proves something else. -/

example : Ledger.AllLaws := Ledger.allLaws
