--------------------------- MODULE SdCardWriteback ---------------------------
EXTENDS Naturals
CONSTANT Bug

Sectors == {"fat", "dir", "a", "b"}
Payload == {"a", "b"}
VARIABLES session, phase, layout, dirty, sent, burst, checkout, tip, history, journal,
          crashed, updated, other, torn
vars == <<session, phase, layout, dirty, sent, burst, checkout, tip, history, journal,
          crashed, updated, other, torn>>
Linked == {"fat", "dir"} \subseteq dirty
Valid == ("dir" \notin dirty \/ "fat" \in dirty) /\ (Linked => Payload \subseteq dirty)
Decode == IF ~Valid THEN 3 ELSE IF Linked THEN session ELSE tip
Settled == phase \in {"between", "end"}
ExpectedLayout == IF session = 1 THEN 1 ELSE IF updated THEN 3 ELSE 2

Init ==
  /\ session = 1 /\ phase = "live" /\ layout = 1
  /\ dirty = {} /\ sent = {} /\ burst = FALSE
  /\ checkout = 0 /\ tip = 0 /\ history = {0} /\ journal = {}
  /\ crashed = FALSE /\ updated = FALSE /\ other = TRUE /\ torn = FALSE

Write(s, startBurst) ==
  /\ phase = "live" /\ s \notin sent
  /\ burst => s = "b"
  /\ startBurst => s = "a" /\ "b" \notin sent
  /\ burst' = startBurst
  /\ sent' = sent \cup {s} /\ dirty' = dirty \cup {s}
  /\ UNCHANGED <<session, phase, layout, checkout, tip, history, journal,
                 crashed, updated, other, torn>>

Pass ==
  /\ phase \in {"live", "closing", "replay"}
  /\ phase # "live" \/ Bug \in {"NoQuiet","Orphan"}
  /\ checkout' = IF Valid \/ Bug = "Invalid" THEN Decode ELSE checkout
  /\ dirty' = IF Bug = "Orphan" /\ ~Linked THEN dirty \ Payload ELSE dirty
  /\ other' = (other /\ Bug # "Rewrite")
  /\ torn' = (torn \/ (phase = "live" /\ burst /\ Linked))
  /\ phase' = CASE phase = "closing" -> "commit"
                [] phase = "replay" -> "restore"
                [] OTHER -> "live"
  /\ UNCHANGED <<session, layout, sent, burst, tip, history, journal, crashed, updated>>

Checkpoint ==
  /\ phase = "commit"
  /\ tip' = checkout /\ history' = history \cup {checkout}
  /\ phase' = IF phase = "commit" THEN "between" ELSE phase
  /\ journal' = journal \cup {<<layout, dirty>>}
  /\ UNCHANGED <<session, layout, dirty, sent, burst, checkout,
                 crashed, updated, other, torn>>

Close ==
  /\ phase = "live"
  /\ phase' = "closing"
  /\ UNCHANGED <<session, layout, dirty, sent, burst, checkout, tip, history,
                 journal, crashed, updated, other, torn>>

Crash ==
  /\ ~crashed /\ phase \in {"live", "closing", "commit"}
  /\ crashed' = TRUE /\ phase' = "replay"
  /\ layout' = IF Bug = "Remap" THEN 4 ELSE layout
  /\ dirty' = IF Bug = "CacheSweep" THEN {} ELSE dirty
  /\ UNCHANGED <<session, sent, burst, checkout, tip, history, journal, updated, other, torn>>

Restore ==
  /\ phase = "restore"
  /\ history' = history \cup {checkout} /\ checkout' = IF Bug = "DropReplay" THEN tip ELSE checkout
  /\ tip' = checkout
  /\ journal' = journal \cup {<<layout, dirty>>}
  /\ phase' = "between"
  /\ UNCHANGED <<session, layout, dirty, sent, burst, crashed, updated, other, torn>>

Update ==
  /\ phase = "between" /\ session = 1 /\ ~updated
  /\ updated' = TRUE
  /\ UNCHANGED <<session, phase, layout, dirty, sent, burst, checkout, tip,
                 history, journal, crashed, other, torn>>

Remount ==
  /\ phase = "between" /\ session = 1
  /\ session' = 2 /\ layout' = (IF updated THEN 3 ELSE 2) /\ phase' = "live"
  /\ dirty' = {} /\ sent' = {} /\ burst' = FALSE
  /\ UNCHANGED <<checkout, tip, history, journal, crashed, updated, other, torn>>

End ==
  /\ phase = "between" /\ session = 2 /\ phase' = "end"
  /\ UNCHANGED <<session, layout, dirty, sent, burst, checkout, tip, history,
                 journal, crashed, updated, other, torn>>

Advance == (\E s \in Sectors, b \in BOOLEAN : Write(s,b)) \/ Close \/ Restore \/ Remount \/ End
           \/ (phase \in {"closing", "replay"} /\ Pass) \/ (phase = "commit" /\ Checkpoint)
Next == Advance \/ Pass \/ Checkpoint \/ Crash \/ Update \/ (phase = "end" /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ WF_vars(Advance)

GuestViewConsistent == checkout \in 0..2 /\ tip \in 0..2 /\ ~torn /\ (Settled => checkout = tip)
LayoutStableInSession == layout = ExpectedLayout
NothingDestroyed ==
  /\ other
  /\ ~Settled => dirty = sent
  /\ Settled /\ sent # Sectors => <<ExpectedLayout, sent>> \in journal
  /\ Settled /\ sent = Sectors => session \in history
EventuallyConsistent == \A s \in 1..2 : (session = s /\ sent = Sectors) ~> (s \in history)
RecoveryFinishes == <>(phase = "end")
=============================================================================
