import Lean

/-!
Fails when a declaration depends on an axiom outside `allowed`. An unfinished
proof counts too, because `sorry` is the axiom `sorryAx`.

Also fails on `@[implemented_by]` and `@[extern]`. Both make a definition run code
that its proofs say nothing about, and the Rust tests compare against what runs.

This does not re-check proofs. `check-proofs.sh` also runs `leanchecker` for that.

Usage, after building the modules that it checks:

    lake exe axiom-check Ledger Ledger.allLaws Ledger.AllLaws

The first argument is a module. Modules in the directory of the same name are
found on disk, so one that nothing imports cannot escape the check. The other
two are optional: a theorem, and the statement that it must prove.
-/

open Lean

def allowed : List Name := [``propext, ``Classical.choice, ``Quot.sound]

def submodules (root : Name) : IO (Array Name) := do
  let dir := (modToFilePath "." root "lean").withExtension ""
  unless ← dir.isDir do return #[]
  let files := (← dir.walkDir).filter (·.extension == some "lean")
  files.mapM fun file => moduleNameOfFileName file none

/-- The constants that a declaration mentions directly. -/
def mentions (info : ConstantInfo) : Array Name :=
  let inValue := match info with
    | .thmInfo proof => proof.value.getUsedConstants
    | .opaqueInfo hidden => hidden.value.getUsedConstants
    | .inductInfo type => type.ctors.toArray
    | other => (other.value?.map (·.getUsedConstants)).getD #[]
  info.type.getUsedConstants ++ inValue

/--
Every axiom that at least one of the declarations depends on. One walk visits
each constant once, which is far faster than asking per declaration.
-/
partial def axiomsOfAll (env : Environment) (names : Array Name) : Array Name :=
  go names.toList {} #[]
where
  go : List Name → NameSet → Array Name → Array Name
    | [], _, found => found
    | name :: rest, seen, found =>
        if seen.contains name then go rest seen found
        else match env.find? name with
          | none => go rest (seen.insert name) (found.push name)
          | some info =>
              let found := if info matches .axiomInfo _ then found.push name else found
              go ((mentions info).toList ++ rest) (seen.insert name) found

/-- Declarations in a module that run other code than what is proven. -/
def replacedCode (data : ModuleData) : Array String := Id.run do
  let mut found := #[]
  for (extension, entries) in data.entries do
    if extension == `Lean.externAttr && !entries.isEmpty then
      found := found.push s!"{entries.size} declarations use @[extern]"
    if extension == `Lean.Compiler.implementedByAttr then
      for entry in entries do
        -- The stored type of this extension's entries.
        let (name, code) : Name × Name := unsafe unsafeCast entry
        -- Lean generates these for every inductive type.
        unless name.getString! == "ctorIdx" && code == name.str "_impl" do
          found := found.push s!"{name} runs {code} because of @[implemented_by]"
  return found

/-- What is wrong with a theorem that should prove a statement, if anything. -/
def proofProblem (env : Environment) (theoremName statement : Name) : Option String :=
  match env.find? theoremName with
  | some (.thmInfo proof) =>
      if proof.type == .const statement [] then none
      else some s!"{theoremName} does not prove {statement}"
  | _ => some s!"there is no theorem {theoremName}"

def main (args : List String) : IO UInt32 := do
  let (root, goal) ← match args with
    | [root] => pure (root.toName, none)
    | [root, proof, statement] => pure (root.toName, some (proof.toName, statement.toName))
    | _ => throw <| .userError "usage: axiom-check <module> [<theorem> <statement>]"
  initSearchPath (← findSysroot)
  let modules := #[root] ++ (← submodules root)
  -- Extensions stay unloaded: loading them would run `initialize` blocks from
  -- the modules under test, and one of those could end this process early.
  let env ← importModules (modules.map fun m => { module := m, importAll := true }) {}
  let mut names := #[]
  let mut failed := false
  for module in modules do
    let some index := env.getModuleIdx? module
      | throw <| .userError s!"module {module} was not loaded"
    let data := env.header.moduleData[index.toNat]!
    for problem in replacedCode data do
      failed := true
      IO.eprintln s!"{module}: {problem}"
    names := names ++ data.constNames
  if let some (proof, statement) := goal then
    if let some problem := proofProblem env proof statement then
      failed := true
      IO.eprintln problem
  if (axiomsOfAll env names).any (!allowed.contains ·) then
    failed := true
    for name in names do
      let bad := (axiomsOfAll env #[name]).filter (!allowed.contains ·)
      unless bad.isEmpty do IO.eprintln s!"{name} depends on {bad.toList}"
  if failed then return 1
  IO.println s!"axiom check passed: {modules.size} modules, {names.size} declarations"
  return 0
