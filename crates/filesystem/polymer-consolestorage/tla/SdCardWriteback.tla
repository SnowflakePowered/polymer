--------------------------- MODULE SdCardWriteback ---------------------------
EXTENDS Naturals
CONSTANT Bug

Sectors == {"fat", "dir", "a", "b"}
Payload == {"a", "b"}
VARIABLES session, phase, layout, dirty, sent, burst, checkout, tip, history, journal,
          crashed, updated, other, torn
vars == <<session, phase, layout, dirty, sent, burst, checkout, tip, history, journal,
          crashed, updated, other, torn>>
Valid == "dir" \notin dirty \/ "fat" \in dirty
Linked == {"fat", "dir"} \subseteq dirty
Decode == IF Linked THEN (IF Payload \subseteq dirty THEN session ELSE 0)
          ELSE IF Valid THEN checkout ELSE 3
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
  /\ ~burst \/ Bug = "NoQuiet" \/ phase = "replay"
  /\ checkout' = IF Valid \/ Bug = "Invalid" THEN Decode ELSE checkout
  /\ dirty' = IF Bug = "Orphan" /\ ~Linked THEN dirty \ Payload ELSE dirty
  /\ other' = (other /\ Bug # "Rewrite")
  /\ torn' = (torn \/ (phase = "live" /\ burst /\ Linked))
  /\ phase' = CASE phase = "closing" -> "commit"
                [] phase = "replay" -> "restore"
                [] OTHER -> "live"
  /\ UNCHANGED <<session, layout, sent, burst, tip, history, journal, crashed, updated>>

Checkpoint ==
  /\ phase \in {"live", "commit"} /\ ~burst
  /\ tip' = checkout /\ history' = history \cup {checkout}
  /\ phase' = IF phase = "commit" THEN "between" ELSE phase
  /\ UNCHANGED <<session, layout, dirty, sent, burst, checkout, journal,
                 crashed, updated, other, torn>>

Close ==
  /\ phase = "live" /\ sent = Sectors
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
  /\ history' = history \cup {checkout} /\ checkout' = tip
  /\ journal' = journal \cup {<<layout, dirty>>}
  /\ phase' = "between"
  /\ UNCHANGED <<session, layout, dirty, sent, burst, tip, crashed, updated, other, torn>>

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

GuestViewConsistent == checkout \in 0..2 /\ tip \in 0..2 /\ ~torn
LayoutStableInSession == layout = ExpectedLayout
NothingDestroyed ==
  /\ other
  /\ ~Settled => dirty = sent
  /\ Settled /\ sent # Sectors => <<ExpectedLayout, sent>> \in journal
  /\ Settled /\ sent = Sectors => session \in history
EventuallyConsistent == \A s \in 1..2 : (session = s /\ sent = Sectors) ~> (s \in history)
RecoveryFinishes == <>(phase = "end")
=============================================================================
