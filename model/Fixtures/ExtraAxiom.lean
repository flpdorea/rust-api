/-- An axiom outside the allowed list, which the check must reject. -/
axiom Fixtures.ExtraAxiom.assumed : 1 = 2

theorem Fixtures.ExtraAxiom.usesIt : 1 = 2 := Fixtures.ExtraAxiom.assumed
