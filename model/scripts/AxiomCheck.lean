import Lean

/-!
Fails when a declaration depends on an axiom outside `allowed`. An unfinished
proof counts too, because `sorry` is the axiom `sorryAx`.

This does not re-check proofs. `check-proofs.sh` also runs `leanchecker` for that.

Usage, after building the modules:

    lake env lean --run scripts/AxiomCheck.lean Ledger

Each argument is a module. Modules in the directory of the same name are
found on disk, so one that nothing imports cannot escape the check.
-/

open Lean

def allowed : List Name := [``propext, ``Classical.choice, ``Quot.sound]

/-- The smallest monad that `collectAxioms` runs in. -/
abbrev AxiomM := StateM Environment

instance : MonadEnv AxiomM where
  getEnv := get
  modifyEnv := modify

def submodules (root : Name) : IO (Array Name) := do
  let dir := (modToFilePath "." root "lean").withExtension ""
  unless ← dir.isDir do return #[]
  let files := (← dir.walkDir).filter (·.extension == some "lean")
  files.mapM fun file => moduleNameOfFileName file none

def main (args : List String) : IO UInt32 := do
  if args.isEmpty then throw <| .userError "expected at least one module"
  initSearchPath (← findSysroot)
  let mut modules : Array Name := #[]
  for arg in args do
    modules := modules.push arg.toName ++ (← submodules arg.toName)
  -- Extensions stay unloaded: loading them would run `initialize` blocks from
  -- the modules under test, and one of those could end this process early.
  let env ← importModules (modules.map fun m => { module := m, importAll := true }) {}
  let mut checked := 0
  let mut failed := false
  for module in modules do
    let some index := env.getModuleIdx? module
      | throw <| .userError s!"module {module} was not loaded"
    for name in env.header.moduleData[index.toNat]!.constNames do
      checked := checked + 1
      let axioms := (collectAxioms name : AxiomM (Array Name)).run' env
      let bad := axioms.filter (!allowed.contains ·)
      unless bad.isEmpty do
        failed := true
        IO.eprintln s!"{name} depends on {bad.toList}"
  if failed then return 1
  IO.println s!"axiom check passed: {modules.size} modules, {checked} declarations"
  return 0
