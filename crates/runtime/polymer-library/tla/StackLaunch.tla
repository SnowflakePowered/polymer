--------------------------- MODULE StackLaunch ---------------------------
EXTENDS Naturals
CONSTANT Bug

VARIABLES rev, order, index, build, snap, running
vars == <<rev, order, index, build, snap, running>>
Stack(r) == IF r = 1 THEN <<"base", "B", "A">> ELSE <<"base", "A", "B">>
Entry(r, s) == [revision |-> r, packs |-> s, winner |-> s[3]]
Empty == Entry(3, <<"", "", "">>)

Init ==
  /\ rev = 0 /\ order = Stack(0)
  /\ index = Entry(0, order) /\ build = Empty
  /\ snap = Empty /\ running = Empty

Edit ==
  /\ rev < 2
  /\ rev' = IF Bug = "NoBump" THEN rev ELSE rev + 1
  /\ order' = Stack(rev + 1)
  /\ UNCHANGED <<index, build, snap, running>>

BeginBuild ==
  /\ build = Empty /\ index.revision # rev
  /\ build' = Entry(rev, order)
  /\ UNCHANGED <<index, rev, order, snap, running>>

Publish ==
  /\ build # Empty
  /\ index' = IF build.revision = rev THEN build
              ELSE IF Bug = "Relabel" THEN [build EXCEPT !.revision = rev] ELSE index
  /\ build' = Empty
  /\ UNCHANGED <<rev, order, snap, running>>

Prepare ==
  /\ snap = Empty /\ running = Empty
  /\ snap' = Entry(rev, order)
  /\ UNCHANGED <<rev, order, index, build, running>>

Launch(supports) ==
  /\ snap # Empty
  /\ LET ready == snap.revision = rev /\ index.revision = rev
         allowed == supports \/ Bug = "DropStep"
         chosen == IF supports THEN snap.packs ELSE <<"", snap.packs[2], snap.packs[3]>>
     IN running' = IF allowed /\ (ready \/ Bug = "StaleIndex")
                   THEN [snap EXCEPT !.packs = chosen, !.winner = index.winner]
                   ELSE Empty
  /\ snap' = Empty
  /\ UNCHANGED <<rev, order, index, build>>

Quit ==
  /\ running # Empty /\ running' = Empty
  /\ UNCHANGED <<rev, order, index, build, snap>>

Next == Edit \/ BeginBuild \/ Publish \/ Prepare \/ Quit \/ \E s \in BOOLEAN : Launch(s)
Spec == Init /\ [][Next]_vars

IndexMatchesStack == index.revision = rev => index = Entry(rev, order)
LaunchSeesOneStackRevision ==
  running # Empty => running.winner = running.packs[3] /\ running.packs[3] = Stack(running.revision)[3]
AllRequiredStepsApplied == running # Empty => running.packs[1] = "base"
=============================================================================
