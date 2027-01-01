# The simulated engine

An engine worked out from its dimensions: the gas in its pipes, cylinders, plenum and turbocharger is computed, and the
sound is what leaves the tailpipe and the air inlet, and what the cylinders put through the structure. It is recorded
like a perfectly clean engine on a silent test bed, every speed and pedal held still, and the recordings go through the
same pipeline as any other. The player and the bank's format are as they were.

- `crates/engine-sim`: the simulation. No dependencies.
- `crates/engine-lab`: the window to run it, hear it and turn its numbers. Needs egui and cpal.
- `engines/*.txt`: the engines, a number a line with its unit and what it is.
- `tools/microphones.py`: fits what a recording's channel does to the engine's sound.

## Use

The window, from this folder:

    cargo run --release -p engine-lab

*Run* plays the engine live; the sliders on the left change it while it runs. Live, the gas is computed in coarse steps
(some 0.5 s of computing for a second of sound on a Ryzen 5800H), with the highs the coarse steps lose put back by a
fixed curve. What is to be judged closely is better made as a run in fine steps, further down. *Record the engine and
make its bank* does all of what follows here.

From the command line:

    cargo build --release --workspace
    target/release/engine-sim record engines/f1-2030-v8-turbo.txt out/simulated/v8_2030 4 data/microphones/on_board_left.txt+data/microphones/on_board_right.txt data/microphones/exhaust_on_board.txt
    target/release/sound-lab simulated <bank.json> <its engine's list> <its exhaust's list> out/simulated/v8_2030/on_board_left.txt out/simulated/v8_2030/exhaust_on_board.txt <new bank.json>

The 4 is the steps the gas is computed in for a sample of sound. Through the recordings' channels 4 and 8 are alike to
0.7 dB in every band. For the places outside the car take 8: at the tailpipe that is within 1.6 dB of 16 steps at all
frequencies, where 4 lose 2 dB at 3 kHz and 17 at 11 kHz.

The new bank has the simulated engine and exhaust, each as loud at full throttle as the one it replaces; the plank,
transmission, kerbs and wind stay. `engine-sim places <engine>` lists the microphones outside the car: ahead of the air
inlet, at the airbox, behind the exhaust and so on.

## Another engine

Copy a file in `engines`, or start from *New engine from a few numbers* (firing angles, banks, bore, stroke and limit;
the rest is set by usual proportions), and change what is known. For 2030, `f1-2030-v8-turbo.txt` is a guess at rules
not yet written: a flat-plane 2.1 l V8 with one turbocharger. What matters most to the sound, in order: the firing
angles and which cylinder is on which bank, how far the primaries' lengths differ, the tailpipe, the boost and the
turbine, the valves' timing, the limiter.

Of a new engine trust the places outside the car. A recording's channel was fitted with the V6, and how much of each
cylinder such a microphone would have of another engine is a guess.

## What speaks for it, and what does not

**The gas.** `crates/engine-sim/tests/pipes.rs` sets the pipes against exact solutions: a shock tube, a loud wave that
steepens, the notes of a pipe open at one end, second order accuracy. The open end's reflection is Levine and
Schwinger's, the pattern of what it throws the exact theory's.

**The engine.** A second model of the same V6, written apart from this one for the purpose, came within 2 % on power
(353 against 357 kW at 11 500 rpm), exhaust temperature, pressure before the turbine and turbocharger speed. The 2006
V8 makes 564 kW at 17 500 rpm, where the real ones made 540 to 560.

**The recordings on board say nothing of whether the engine is right.** With each channel's response fitted, the
simulated V6 is 2.5 dB (left) and 2.6 dB (right) from the harmonics at speeds held out of the fit. But so is one equal
pulse a cycle with no engine behind it, to the tenth of a dB. Those microphones have in effect one cylinder, through a
response with notches 20 dB deep: they fix what a channel makes of the engine, not the engine. None of fifteen
dimensions, moved two standard deviations either way, changed the held-out error by more than some 0.1 dB. The
dimensions in the V6's file are therefore from the rules and the literature, not from the recordings.

Two recordings from Monza were kept out of everything. The simulated V6 through the same channels is 5.9 and 7.2 dB from
them, the real recordings the channels were fitted to 5.4 and 6.8 dB: a channel holds for its own recordings, and another
car or track is as far off as that whatever makes the sound.

**The exhaust's channel says a little.** There the simulated engine does better than a pulse a cycle (5.2 against 7.2 dB,
held out), for it has the multiples of three that a bank of three evenly firing cylinders makes.

**Off the pedal** the recordings keep the harmonics they have on it, 2 dB apart on board at the same speed, and the
exhaust's multiples of three lead the others by 15 dB. So at least one whole bank goes on firing evenly, braking or not,
which fits an engine that charges the battery. `charge` in the V6's file holds 15 % of the pedal for it,
some 90 to 115 kW on 20 to 29 kg/h, within what the rules let an engine burn at that power (C5.2.5). How loud that is
the recordings cannot say: the broadcast evens out their loudness. The simulated banks are therefore quieter off the
pedal than those made from recordings, by what the simulation has for it.

**The places outside the car** rest on acoustics alone. Nothing recorded there was used or compared.

## Not known, or not done

- The film of the Alpine being started (`alpine_start_hp.wav`) has, at part throttle from 3900 to 5400 rpm, multiples of
  two and four of the cycle in front. This V6 firing evenly cannot make those: the revs inferred for that film are wrong,
  or cylinders were cut. It was left out of the fit.
- The turbocharger's tones are as loud as an estimate has them, for seven full blades, a number not known either. At full
  throttle they are as loud ahead of the car as the exhaust is there (104 dB each): turn them with `[whine]` in the
  engine's file or with the source's gain in the window.
- A metre from the tailpipe the V6 makes some 127 dB at full throttle; what was found in the literature is 128 to 134.
  The banks are not touched by this, for they are made as loud as the ones they replace.
- The pipes are one-dimensional: no cross modes in the plenum or the tailpipe, which begin near 3 kHz.
- No knock, no misfires, no valve bounce, no gear whine; the last is the gearbox layer's.
- The microphone files are made from recordings, so they stay in `data`, which is not published. Without them the window
  and the program have the places alone.

To fit the channels again, or those of other recordings:

    python tools/microphones.py engines/f1-2026-v6-turbo.txt data/microphones on_board_left=data/reference/onboard_0.csv on_board_right=data/reference/onboard_1.csv exhaust_on_board=data/reference/exhaust.csv
