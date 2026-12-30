/-- Running this calls C code that no proof covers. The check must reject it. -/
@[extern "lean_nat_add"]
def Fixtures.Extern.first (n _ : Nat) : Nat := n
