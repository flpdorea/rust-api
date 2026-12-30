/-! Proofs that use only standard axioms, so the check must accept them. -/

theorem Fixtures.Clean.excludedMiddle (p : Prop) : p ∨ ¬p := Classical.em p

theorem Fixtures.Clean.arithmetic (a b : Int) (h : a < b) : a - b < 0 := by omega

theorem Fixtures.Clean.sumAppend (xs ys : List Int) :
    (xs ++ ys).sum = xs.sum + ys.sum := by
  simp [List.sum_append]

theorem Fixtures.Clean.functions (f g : Int → Int) (h : ∀ x, f x = g x) : f = g :=
  funext h

/-- A statement that nothing here proves. -/
def Fixtures.Clean.Claim : Prop := ∀ a b : Int, a + b = b + a
