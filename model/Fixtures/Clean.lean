/-- Uses only standard axioms, so the check must accept it. -/
theorem Fixtures.Clean.excludedMiddle (p : Prop) : p ∨ ¬p := Classical.em p
