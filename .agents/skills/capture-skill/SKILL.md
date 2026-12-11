---
name: capture-skill
description: Reconstruct and validate game ability or enemy physics from opt-in manual authoritative captures, replay tests, and a visual prediction overlay; use before adding shared simulation mechanics.
---

# Capture, reconstruct, validate

Use this workflow when an ability or enemy mechanic is not fully understood. Treat the official server as the source of observations, not as source code you possess. Authored playtest scripts and ability descriptions are references, not proof of legacy server behavior. Read AGENTS.md and inspect the current branch. Keep game mechanics independent from rendering, transport, and user-input policy.

## 1. Inspect before instrumenting

Read the protocol schema, frame decoder, entity merging, command transport, movement predictor, catalog/defaults and current ability implementation. Identify the correct hero, slot, projectile types, units, server tick rate, presence bits, status timers, and any fields that might be omitted. Never infer a missing field is an explicit zero. Determine whether the ability uses movement bearing, another aim source, a toggle or a delayed cast. Collect observations through manual gameplay.

Before writing instrumentation, identify the precise lifecycle hooks:
- Outgoing: after the transport accepts the final encoded command, use the actual payload and the previous accepted input to reconstruct the effective input. Do not record a speculative command before safety filtering or a failed send.
- Incoming: inspect the decoded frame before it is consumed by the world update, collect fresh field and packed-update masks, and then inspect the merged authoritative world. A merged value can be old even when the entity appears in the frame. The render interpolator is never the source of measurements.
- Rendering: use the existing game-space transform and clipping rectangle; no changes to controls or server traffic.
- Lifetime: create one recorder and one preview state per session. Reset on reconnect, area change, hero change, capture clear and disable. Avoid globals that accidentally combine multiple clients.

## 2. Temporary F1 capture

Add a session-only, off-by-default checkbox in the existing F1 console, beside its copy/clear controls. Use a compact versioned JSON Lines format, one observation per line, with explicit record kinds. Clearing the console also clears capture state; disabling the checkbox stops observations. Keep ordinary logging and transport intact. Bound capture memory, surface dropped records, and avoid expensive decoding when disabled.

Record:

- Context: map/region/area identity, epoch, complete area rectangle and zone bounds, friction/geometry, tick rate and coordinate/time units.
- Accepted outgoing input: exact ability key down/up, command sequence, previous and effective mouse/keyboard state, shooter position, ability level, energy, cooldown, and local monotonic time. Publish only after transport accepts the command; that is not a server acknowledgement.
- Every authoritative frame relevant to the cast: observation index, raw server timestamp and presence, acknowledged sequence, reset/complete/area changes. Never use interpolated or locally predicted positions as measured ground truth.
- Shooter and projectiles: stable observation identity, type, ID, raw position/radius, velocity/angle/owner/phase/timers when supplied. Log absent values as null and include fresh-field flags for schema and packed movement deltas. Include other plausible owners if attribution is ambiguous.
- Spawn/sample/disappear: distinguish first observed position from exact birth, removal from visibility loss, and reused entity IDs from continuation. Split reused IDs at spawn/removal/epoch boundaries.
- Nearby target observations: positions, radii, velocities, type, effects, harmless/frozen state and timers before/after contact, fresh-field markers. Bound target count and report truncation.

Do not record cookies, tokens, credentials, chat, raw packets or account names. Record enough pre/post frames to observe launch and disappearance. Copy logs only on user request; keep raw logs out of version control.

## 3. Collect independent cases

Ask the human to enable capture, clear logs, close F1, cast manually, wait until the effect ends, reopen F1 and copy all logs to separate files. Use an empty area when possible, then targets and walls. Collect each ability level; stationary, continuous movement, changed direction, stopping, wall/corner bounce, contact, miss, cooldown and energy cases. Test different tick rates if relevant. One ID may be reused for several casts. Request missing cases rather than asserting unmeasured behavior.

## 4. Fit the smallest physical model

Parse JSONL; separate casts by epoch and lifecycle, order observations by server tick/time (handle wrap, gaps and duplicate/omitted updates), and compare actual per-tick displacements. Check spawn offset, radius versus diameter, units per second versus per tick, acceleration, lifetime, wall clamping/reflection, ownership and phase transitions. Infer exact update order only from evidence. Fit some cases and validate on independent cases. Record residuals per phase, sample counts and missing ticks. Do not fit by copying the next measured projectile position into the prediction.

For a projectile, derive its model in this order:

1. Group observations into independent shots using cast edges, server sequence, epoch, entity type, owner and entity lifetime. Compare the actual positions of all plausible shooters at the first observed tick; if two owners are plausible, mark the sample ambiguous instead of choosing silently.
2. Recover the simulation tick index from the server timestamp and tick rate (e.g. round elapsed milliseconds times rate divided by 1000). Check consecutive indices, wraparound, timestamp quantization and missing positions. Do not use the arrival interval of network packets as the physics timestep.
3. For consecutive fresh positions compute the displacement vector, its norm and direction. Fit speed in units per tick, acceleration or drag, and angular changes. Compare every ability level independently. A constant displacement suggests constant speed; a linear change suggests constant acceleration; a geometric change suggests multiplicative drag. These are hypotheses to test, not rules to assume.
4. Determine the initial offset relative to the owner's authoritative same-tick position. Separate the first *observed* position from a hypothesized birth position one or more ticks earlier. Distinguish a collision radius from a displayed diameter. Compare candidate birth timing against independent casts and keep uncertainty explicit.
5. At a wall, compare the last interior point and first contact point. Test clamp-then-reflect versus reflect-the-excess, corner tie order, and the boundary inset by the actual radius. For a returning projectile, calculate the vector to the owner at each candidate tick, not just the original firing position. Determine whether owner motion is applied before or after projectile motion. Test whether return starts after a timer, distance, wall collision or a speed change, and identify the removal/catch threshold.
6. For an area effect or toggle, track the actual effect/circle entity, radius, activation and deactivation times, and the target timers. Verify whether contacts are instantaneous, swept or continuous, whether a projectile passes through targets, whether a target can be affected twice, and whether an effect changes collision eligibility or only movement.
7. Implement a small pure state machine (position, direction, velocity, age/phase, ownership and effect state) with a one-tick step. Derive the path by stepping it repeatedly. The input is geometry, owner/target observations and the timestep; the output is the new state and any contact/events. Do not introduce a second approximation for the renderer.
8. Replay independent samples from the locked first observation, without feeding back the projectile positions. For each fresh tick calculate Euclidean error between predicted and measured position. Report sample count, maximum and mean error, the first divergent tick, and the error by phase. Compare endpoint and disappearance timing separately. If errors grow only while the owner moves, check owner time alignment and future movement assumptions before changing projectile constants. Preserve unsupported cases as explicit limits.

Extract pure state transitions and geometry into the shared simulation crate once available; the server steps one tick and prediction reuses the same function on a copy. Keep input policy separate from the shared physics model. Do not introduce a second physics implementation just for preview.

## 5. Visual verification

Add a separate off-by-default F1 checkbox immediately beside Capture. It is a render-only diagnostic and must not change input. Draw the whole predicted trajectory, direction/phase colors, periodic radius circles, and actual authoritative sample dots in distinct colors. Clip to the game viewport and use the existing world-to-screen transform.

Before casting show a forecast from known facing and current movement. On a manually accepted cast, arm tracking and lock the first attributable projectile observation, with clear labeling that this is spawn-locked rather than proof of exact birth. Keep a fixed initial forecast, update the future using the latest player movement and reconstruct past homing from actual owner history. Do not assimilate subsequent projectile positions into the physics replay. Report physics error separately from initial forecast error; future human movement is unknowable. Do not count stale/no-position-delta frames as fresh samples; report missing ticks and samples beyond model separately. Retain the completed overlay briefly for inspection. Reset at area/hero/session changes.

### Practical recorder and preview data contract

Use a versioned JSON Lines contract, not human-formatted float strings. For example, the following are illustrative records (the numbers are placeholders, not actual game constants):

```jsonl
{"version":1,"event":"context","epoch":2,"tick_rate":60,"region":"example","area":1,"bounds":[0,0,1000,500]}
{"version":1,"event":"command","epoch":2,"seq":19,"slot":1,"edge":"down","level":3,"owner_id":1,"owner_xy":[100,120],"mouse":[150,0],"keys":[]}
{"version":1,"event":"frame","epoch":2,"obs":41,"server_time_ms":700,"ack":19}
{"version":1,"event":"owner","epoch":2,"obs":41,"id":1,"xy":[100,120],"angle":null,"fresh_xy":[true,true]}
{"version":1,"event":"spawn","epoch":2,"obs":41,"id":84,"generation":1,"type":9,"xy":[124,120],"radius":12,"owner_id":null,"fresh_xy":[true,true]}
{"version":1,"event":"sample","epoch":2,"obs":42,"id":84,"generation":1,"xy":[136,120],"radius":12,"fresh_xy":[true,true]}
{"version":1,"event":"disappear","epoch":2,"obs":70,"id":84,"generation":1,"reason":"removed"}
```

Use actual schema field identifiers and units in the real implementation. Never fabricate a field to match this example. Include distinct freshness for x/y/radius; for packed position updates, the flags may differ from the schema delta flags. Preserve exact float values with sufficient round-trip precision. A record's epoch, observation index and entity generation form the join key; do not assume one projectile per cast.

Maintain two distinct visual modes within the preview toggle:

- **Forecast**: the complete predicted path from the current player pose and intended input before the cast. After an accepted manual cast, freeze the initial path. This demonstrates what the predictor would have known at decision time.
- **Replay**: lock the first observed entity state and evolve the pure model using actual owner history at the same server ticks. Render the simulated past and measured samples separately; recompute only the future from the latest owner motion. This isolates physics accuracy from unpredictable human input. Report the initial forecast error separately.

For a moving owner, keep a tick-indexed history of authoritative owner positions and interpolate only when a gap is explicitly marked as inferred. Do not count inferred samples as measured validation. Keep the model state at the first observation and replay from that state when new owner history arrives. Do not restart at the latest measured projectile position. Match each spawned entity to a separate preview trail, including fans or multiple simultaneous projectiles.

In the overlay, use a continuous polyline for the forecast, a contrasting polyline for the replay, small circles for raw samples, and radius outlines at representative ticks. Mark the outward/return phase change, wall contacts and expected disappearance if applicable. Display the maximum error, sample count and missing ticks. Clamp the history size and avoid rebuilding the entire forecast on every render frame when the authoritative tick has not changed.

## 6. Validate and clean up

Add tests against reduced independent numeric observations, not only a simulator predicting itself. Each fixture needs a source description, tick rate, initial state, geometry, level, owner history, observed positions, and expected lifetime or disappearance when measured. Include stationary and moving owners, repeated IDs, wall contacts, phase changes, packed updates, missing fields, failed transport sends and release behavior as applicable. Compare predicted coordinates with tolerances justified by wire float precision. A small error at the first sample alone does not establish accuracy; test complete paths and independent casts. Run the relevant tests and build a release executable for visual checks. Clearly state what is inferred and what is verified, and do not claim live compatibility from unit tests.

Ask the human to verify the overlay in the live game, including changes in movement after the cast. If the measured replay diverges, collect a focused case and fix the pure model; if only the forecast diverges, investigate the future-owner prediction rather than fitting projectile constants to unknown movement. Once the user approves, preserve the reusable pure model and reduced replay tests, and remove temporary capture/preview UI and instrumentation when requested. Never discard the user's raw captures.
