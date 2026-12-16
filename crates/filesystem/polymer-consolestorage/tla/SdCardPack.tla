--------------------------- MODULE SdCardPack ---------------------------
EXTENDS Naturals
CONSTANT Bug

Paths == {"kept", "dropped", "new", "save"}
Empty == [p \in Paths |-> 0]
VARIABLES op, before, work, tip, catalog, checkpoint, phase, todo, mounted, crashed, commits
vars == <<op, before, work, tip, catalog, checkpoint, phase, todo, mounted, crashed, commits>>
Pending == phase \notin {"idle", "done", "rolledBack"}
Old == IF op \in {"update", "unbind"} THEN {"kept", "dropped"} ELSE {}
New == IF op = "unbind" THEN {} ELSE {"kept", "new"}
Value(p) ==
  CASE p \in New -> 2
    [] p \in Old /\ (before[p] = 1 \/ Bug = "DeleteEdit") -> 0
    [] OTHER -> before[p]

Init ==
  /\ op \in {"create", "bind", "unbind", "update"}
  /\ before \in [Paths -> {0,1,3}]
  /\ (op = "create" => before = Empty)
  /\ work = before /\ tip = 0 /\ catalog = 0 /\ checkpoint = {}
  /\ phase = "idle" /\ todo = {} /\ mounted = FALSE /\ crashed = FALSE /\ commits = 0

Mount ==
  /\ ~mounted /\ (~Pending \/ (Bug = "RecoverMount" /\ phase = "recover"))
  /\ mounted' = TRUE
  /\ UNCHANGED <<phase, work, tip, catalog, checkpoint, todo, crashed, commits>>

Unmount ==
  /\ mounted /\ mounted' = FALSE
  /\ UNCHANGED <<phase, work, tip, catalog, checkpoint, todo, crashed, commits>>

Begin ==
  /\ phase = "idle" /\ (~mounted \/ Bug = "Mounted")
  /\ phase' = "prepare"
  /\ UNCHANGED <<work, tip, catalog, checkpoint, todo, mounted, crashed, commits>>

Prepare ==
  /\ phase = "prepare"
  /\ checkpoint' = IF Bug = "SkipCheckpoint" THEN {} ELSE checkpoint \cup {work}
  /\ todo' = Old \cup New /\ phase' = "apply"
  /\ UNCHANGED <<work, tip, catalog, mounted, crashed, commits>>

Copy(p) ==
  /\ phase = "apply" /\ p \in todo
  /\ work' = [work EXCEPT ![p] = Value(p)]
  /\ todo' = todo \ {p}
  /\ UNCHANGED <<phase, tip, catalog, checkpoint, mounted, crashed, commits>>

Commit ==
  /\ phase = "apply" /\ todo = {}
  /\ IF Bug = "EarlyPublish"
     THEN /\ catalog' = 1 /\ phase' = "finish" /\ UNCHANGED <<tip, commits>>
     ELSE /\ tip' = 1 /\ commits' = commits + 1 /\ phase' = "publish" /\ UNCHANGED catalog
  /\ UNCHANGED <<work, checkpoint, todo, mounted, crashed>>

Publish ==
  /\ phase = "publish" /\ catalog' = 1 /\ phase' = "finish"
  /\ UNCHANGED <<work, tip, checkpoint, todo, mounted, crashed, commits>>

Rollback ==
  /\ phase = "publish" /\ catalog = 0
  /\ work' \in checkpoint /\ tip' = 2 /\ phase' = "abort"
  /\ UNCHANGED <<catalog, checkpoint, todo, mounted, crashed, commits>>

Finish ==
  /\ phase \in {"finish", "abort"}
  /\ phase' = IF phase = "finish" THEN "done" ELSE "rolledBack"
  /\ UNCHANGED <<work, tip, catalog, checkpoint, todo, mounted, crashed, commits>>

Crash ==
  /\ Pending /\ ~crashed /\ crashed' = TRUE
  /\ phase' = "recover" /\ todo' = {}
  /\ UNCHANGED <<work, tip, catalog, checkpoint, mounted, commits>>

Recover ==
  /\ phase = "recover"
  /\ phase' = CASE catalog = 1 -> IF Bug = "Replay" THEN "prepare" ELSE "finish"
                [] tip = 1 -> "publish"
                [] tip = 2 -> "abort"
                [] OTHER -> "prepare"
  /\ work' = IF tip = 0 THEN before ELSE work
  /\ UNCHANGED <<tip, catalog, checkpoint, todo, mounted, crashed, commits>>

Progress == Prepare \/ (\E p \in Paths : Copy(p)) \/ Commit \/ Publish \/ Rollback \/ Finish \/ Recover
Next == (Mount \/ Unmount \/ Begin \/ Crash \/ Progress) /\ UNCHANGED <<op, before>>
Spec == Init /\ [][Next]_vars /\ WF_vars(Progress /\ UNCHANGED <<op, before>>)
GameFilesUntouched == \A p \in Paths \ (Old \cup New) : work[p] = before[p]
GameEditsInHistory == work # before => before \in checkpoint
UnbindKeepsGameEdits == \A p \in Old \ New : before[p] = 3 => work[p] = 3
UpdateMatchesNewPack ==
  /\ tip = 1 => (\A p \in New : work[p] = 2) /\ (\A p \in Old \ New : work[p] # 1)
  /\ tip = 2 => work = before
PendingUpdatePreventsLaunch == Pending => ~mounted
PublishedVariantMatchesCommittedCard ==
  /\ catalog = 1 => tip = 1
  /\ ~Pending => (catalog = 1 <=> tip = 1)
PublishedOnce == commits <= 1
UpdateEventuallyCompletesOrRecovers == Pending ~> ~Pending
=============================================================================
