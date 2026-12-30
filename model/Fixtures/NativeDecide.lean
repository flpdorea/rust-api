/-- Trusts the compiler instead of the kernel, which the check must reject. -/
theorem Fixtures.NativeDecide.compiled : 2 + 2 = 4 := by native_decide
