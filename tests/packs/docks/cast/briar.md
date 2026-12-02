---
schema: cast
id: briar
control_type: npc
place: gate_yard
meter_bases:
  might: 2
name: Briar
idle:
  eligible: true
rules:
  - id: ask
    when:
      verb: ask
      target: actor
    do:
      - flag:
          of: world
          id: passage
          value: true
      - narrate:
          to: self
          text: Briar steps aside.
---
Briar blocks the yard and does not step aside.
