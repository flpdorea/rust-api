set_option debug.skipKernelTC true in
/-- A false statement that the kernel never saw, which the check must reject. -/
theorem Fixtures.SkipKernel.unchecked : 1 = 2 := by decide +kernel
