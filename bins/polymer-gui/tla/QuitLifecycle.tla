--------------------------- MODULE QuitLifecycle ---------------------------
(***************************************************************************)
(* Quick Resume quit racing the emulator process exit.                     *)
(*                                                                         *)
(* Rust mapping (src/app/actor/state.rs, src/app/coordinator_commands.rs,  *)
(*               src/app/coordinator_game.rs, src/app/coordinator_input.rs,*)
(*               src/app/actor/mod.rs):                                    *)
(*   active    GameHost::is_active(token) for the quitting game            *)
(*   process   the emulator process: "running" or "exited"                 *)
(*   quitting  ShellCoordinator::quitting                                  *)
(*   resumable Close::resumable, from LaunchInstance.close({ resumable })  *)
(*   close     the StateActor Close future: "idle", "awaiting" = awaiting  *)
(*             the Quit reply after begin_quit, "done", "closed" = a       *)
(*             non-resumable close that called close_game directly        *)
(*   reply     the controller session's onQuit reply: "none", "state"      *)
(*             (Ok(Some(bytes))), "empty" (Ok(None)), "error" (Err, which  *)
(*             includes the session being dropped by finish_active_game)   *)
(*   outcome   what finish_quit did to the QuickResumeStore entry:         *)
(*             "untouched", "committed", "removed", "reported" (removed    *)
(*             and a quickresumeerror instance event emitted)              *)
(*                                                                         *)
(* QuickResumeStore::take already deleted any earlier entry at launch, so  *)
(* "untouched" leaves no entry: only a "state" reply loses data.           *)
(*                                                                         *)
(* Fixed = TRUE models resuming Close with GuiState::with instead of       *)
(* with_active. close_game is already token-guarded: request_close returns *)
(* FALSE once finish_active_game has run.                                  *)
(***************************************************************************)
EXTENDS TLC

CONSTANTS Fixed

VARIABLES active, process, quitting, resumable, close, reply, outcome

vars == <<active, process, quitting, resumable, close, reply, outcome>>

TypeOK ==
  /\ active \in BOOLEAN
  /\ process \in {"running", "exited"}
  /\ quitting \in BOOLEAN
  /\ resumable \in BOOLEAN
  /\ close \in {"idle", "awaiting", "done", "closed"}
  /\ reply \in {"none", "state", "empty", "error"}
  /\ outcome \in {"untouched", "committed", "removed", "reported"}

Init ==
  /\ active = TRUE
  /\ process = "running"
  /\ quitting = FALSE
  /\ resumable \in BOOLEAN
  /\ close = "idle"
  /\ reply = "none"
  /\ outcome = "untouched"

BeginQuit ==
  /\ close = "idle"
  /\ active
  /\ ~quitting
  /\ resumable
  /\ quitting' = TRUE
  /\ close' = "awaiting"
  /\ UNCHANGED <<active, process, resumable, reply, outcome>>

CloseNow ==
  /\ close = "idle"
  /\ active
  /\ ~quitting
  /\ ~resumable
  /\ close' = "closed"
  /\ active' = FALSE
  /\ process' = "exited"
  /\ UNCHANGED <<quitting, resumable, reply, outcome>>

PluginReply ==
  /\ close = "awaiting"
  /\ reply = "none"
  /\ reply' \in IF active THEN {"state", "empty", "error"} ELSE {"error"}
  /\ UNCHANGED <<active, process, quitting, resumable, close, outcome>>

ProcessExit ==
  /\ process = "running"
  /\ process' = "exited"
  /\ UNCHANGED <<active, quitting, resumable, close, reply, outcome>>

PollTarget ==
  /\ active
  /\ process = "exited"
  /\ active' = FALSE
  /\ quitting' = FALSE
  /\ UNCHANGED <<process, resumable, close, reply, outcome>>

Settled ==
  CASE reply = "state" -> "committed"
    [] reply = "empty" -> "removed"
    [] reply = "error" -> "reported"

ResumeClose ==
  /\ close = "awaiting"
  /\ reply # "none"
  /\ close' = "done"
  /\ IF active \/ Fixed
       THEN /\ outcome' = Settled
            /\ quitting' = FALSE
            /\ active' = FALSE
            /\ process' = "exited"
       ELSE UNCHANGED <<outcome, quitting, active, process>>
  /\ UNCHANGED <<resumable, reply>>

Done ==
  /\ close # "awaiting"
  /\ ~active
  /\ UNCHANGED vars

Next == BeginQuit \/ CloseNow \/ PluginReply \/ ProcessExit \/ PollTarget \/ ResumeClose \/ Done

Spec == Init /\ [][Next]_vars
        /\ WF_vars(BeginQuit) /\ WF_vars(CloseNow) /\ WF_vars(PluginReply) /\ WF_vars(PollTarget)
        /\ WF_vars(ResumeClose)

QuitSettles == close = "done" => outcome # "untouched"

ClosedUnsaved == ~resumable => (reply = "none" /\ outcome = "untouched")

StateKept == (close = "done" /\ reply = "state") => outcome = "committed"

QuitCompletes == <>(close # "awaiting" /\ ~active)
=============================================================================
