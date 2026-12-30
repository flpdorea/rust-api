import Lean.Data.Json
import Ledger.Execute

/-!
Runs the model as a process, so that Rust tests can compare against it.

Each input line is a JSON request, or `"reset"` to start again from an empty
ledger. Each output line has the result and the whole state after the request.
-/

open Lean (Json)
open Ledger

namespace Wire

def actor (json : Json) : Except String Actor :=
  match json.getObjValAs? Nat "user" with
  | .ok id => .ok (.user id)
  | .error _ => .operator <$> json.getObjValAs? Nat "operator"

def requestedKind : String → Except String RequestedKind
  | "customer" => .ok .customer
  | "system" => .ok .system
  | other => .error s!"unknown account kind {other}"

def command (json : Json) : Except String Command := do
  match ← json.getObjValAs? String "type" with
  | "openAccount" =>
      return .openAccount (← requestedKind (← json.getObjValAs? String "kind"))
        (← json.getObjValAs? String "currency")
  | "postTransfer" =>
      return .postTransfer (← json.getObjValAs? Nat "source")
        (← json.getObjValAs? Nat "destination") (← json.getObjValAs? Int "amount")
  | "reverseTransfer" => return .reverseTransfer (← json.getObjValAs? Nat "transfer")
  | other => .error s!"unknown command {other}"

def request (json : Json) : Except String Request := do
  return ⟨← actor (← json.getObjVal? "actor"), ← json.getObjValAs? String "key",
    ← command (← json.getObjVal? "command")⟩

def ofKind : AccountKind → Json
  | .customer owner => json% { "customer": $owner }
  | .system => "system"

def ofTransfer (transfer : Transfer) : Json :=
  json% {
    "source": $transfer.source, "destination": $transfer.destination,
    "amount": $transfer.amount, "reverses": $transfer.reverses }

def ofEvent : Event → Json
  | .accountOpened id kind currency =>
      json% { "type": "accountOpened", "id": $id, "kind": $(ofKind kind), "currency": $currency }
  | .transferPosted id transfer =>
      json% { "type": "transferPosted", "id": $id, "transfer": $(ofTransfer transfer) }

def ofError : Error → Json
  | .forbidden => "forbidden"
  | .keyConflict => "keyConflict"
  | .amountNotPositive => "amountNotPositive"
  | .sameAccount => "sameAccount"
  | .accountNotFound => "accountNotFound"
  | .currencyMismatch => "currencyMismatch"
  | .transferNotFound => "transferNotFound"
  | .isReversal => "isReversal"
  | .alreadyReversed => "alreadyReversed"
  | .insufficientFunds => "insufficientFunds"
  | .overflow => "overflow"

def ofAccount (account : Account) : Json :=
  json% {
    "kind": $(ofKind account.kind), "currency": $account.currency, "balance": $account.balance }

def reply (state : State) (result : Except Error Event) : Json :=
  let result := match result with
    | .ok event => json% { "ok": $(ofEvent event) }
    | .error error => json% { "error": $(ofError error) }
  json% {
    "result": $result,
    "accounts": $(state.accounts.map ofAccount),
    "transfers": $(state.transfers.map ofTransfer) }

end Wire

partial def serve (input output : IO.FS.Stream) (state : State) : IO Unit := do
  let line ← input.getLine
  if line.isEmpty then return
  let json ← IO.ofExcept (Json.parse line)
  if json == "reset" then
    serve input output .empty
  else
    let request ← IO.ofExcept (Wire.request json)
    let (state, result) := execute state request
    output.putStrLn (Wire.reply state result).compress
    output.flush
    serve input output state

def main : IO Unit := do
  serve (← IO.getStdin) (← IO.getStdout) .empty
