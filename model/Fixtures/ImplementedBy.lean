def Fixtures.ImplementedBy.other (_ : Nat) : Nat := 2

/-- Proofs see the identity, but running it returns 2. The check must reject it. -/
@[implemented_by Fixtures.ImplementedBy.other]
def Fixtures.ImplementedBy.identity (n : Nat) : Nat := n
