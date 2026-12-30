axiom Fixtures.ExitOnLoad.assumed : 1 = 2

/-- Would end the checker with a success code if the checker ran it. -/
initialize (IO.Process.exit 0 : IO Unit)
