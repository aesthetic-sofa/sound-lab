# python microphones.py <engine.txt> <out folder> <name>=<reference.csv>[@<spread>]...: what each channel of some recordings makes
# of a simulated engine, as microphone files for engine-sim and engine-lab. From the repository's folder, with
# engine-sim built (cargo build --release) and numpy. The references: sound-lab reference <bank.txt> <channel> <out.csv>.
# For the 2026 V6:
#   python tools/microphones.py engines/f1-2026-v6-turbo.txt data/microphones on_board_left=data/reference/onboard_0.csv@20
#     on_board_right=data/reference/onboard_1.csv@20 exhaust_on_board=data/reference/exhaust.csv@7
#
# The engine runs at every speed the recordings have, on the pedal. A channel hears its exhaust, its air inlet and each
# cylinder's blows through the structure, each by a smooth response of its own, and all by one fine response (16 points
# an octave: what stands about a microphone makes notches 20 dB deep and a few per cent wide). Fitted on every other
# 2 % step of speed, judged on those between, from 100 to 3300 Hz. Over that, and for the noise between the
# lines, third octaves are matched at full quality. From 2 to 3.4 kHz, where the noise counts as much as the lines, all
# of it together is then laid on the recordings' at every point of the response. The references have no phases: over how
# many milliseconds a channel spreads what it hears (20 at most; 7 if nothing is said) is judged by how peaked the
# recordings are.
#
# Each channel is also fitted with no engine at all: one pulse a cycle in place of the sources. A channel where that does
# as well says nothing of whether the simulated engine is right, only what the channel does to it.
import os
import subprocess
import sys
import tempfile

import numpy as np

K = 240
PROGRAM = os.environ.get('ENGINE_SIM') or os.path.join('target', 'release', 'engine-sim' + ('.exe' if os.name == 'nt' else ''))
PER_OCTAVE, BEND = 16, 8.0
GRID = 80 * 2 ** (np.arange(int(np.ceil(PER_OCTAVE * np.log2(3600 / 80))) + 1) / PER_OCTAVE)
COARSE = {'exhaust': np.array([80, 200, 500, 1200, 3600.]), 'structure': np.array([150, 500, 1300, 3600.]), 'inlet': np.array([150, 500, 1300, 3600.])}
OVER = np.array([3400, 4200, 5300, 6700, 8400, 10600, 13300.])
NOISE = np.array([120, 200, 320, 500, 800, 1250, 2000, 3150, 4200, 5300, 6700, 8400, 10600, 13300.])
SOURCES = ('exhaust', 'noise', 'inlet', 'turbo', 'structure')
PEDALS = {0: 1.0, 1: 0.5}  # the recordings' classes (model::class): 0 full throttle, 1 part (2, off it, is left out)
LEAST = 1e-3  # what lies 30 dB under a point's loudest harmonic counts no more
RHO = 1.184


def speed(step):
    return 3000 * np.exp(0.02 * (step + 0.5))


def hats(f, knots):
    """Each knot's share at each frequency, straight between them over the logarithm."""
    x = np.interp(np.log(np.maximum(f, 1)), np.log(knots), np.arange(len(knots)))
    i = np.minimum(x.astype(int), len(knots) - 2)
    out = np.zeros((len(f), len(knots)))
    out[np.arange(len(f)), i], out[np.arange(len(f)), i + 1] = 1 - (x - i), x - i
    return out


def reference(path):
    """The recordings' harmonics: (step, class) -> power of the lines, of the noise, cycles. Each recording's own
    loudness is taken out first."""
    rows = np.genfromtxt(path, delimiter=',', skip_header=1)
    recording, kind, rpm, n = rows[:, 0].astype(int), rows[:, 1].astype(int), rows[:, 2], rows[:, 3]
    power, moves = rows[:, 6:6 + K], rows[:, 6 + K:6 + 2 * K]
    step = np.floor(np.log(rpm / 3000) / 0.02).astype(int)
    level = np.log(power[:, :60].sum(1) + 1e-30)
    cells, who = sorted(set(zip(kind, step))), sorted(set(recording))
    A = np.zeros((len(rows), len(cells) + len(who)))
    for i in range(len(rows)):
        A[i, cells.index((kind[i], step[i]))] = A[i, len(cells) + who.index(recording[i])] = 1
    w = np.sqrt(n)
    A, b = np.vstack([A * w[:, None], 0.1 * np.eye(A.shape[1])[len(cells):]]), np.r_[level * w, np.zeros(len(who))]
    loud = np.linalg.lstsq(A, b, rcond=None)[0][len(cells):]
    gain = np.exp(-loud[[who.index(r) for r in recording]])[:, None]
    power, moves = power * gain, np.minimum(moves * gain, 0.999 * power * gain)
    out = {}
    for c, s in cells:
        at = (kind == c) & (step == s)
        if n[at].sum() < 12:
            continue
        w = np.minimum(n[at], 40)[:, None] / np.minimum(n[at], 40).sum()
        p = np.exp((w * np.log(power[at] + 1e-30)).sum(0))
        share = (w * moves[at] / np.maximum(power[at], 1e-30)).sum(0)
        out[s, c] = (p * (1 - share), p * share, n[at].sum())
    return out


def simulate(engine, points, folder, *more):
    """The program's numbers for each point and source: the lines (complex) and the noise."""
    listing, result = os.path.join(folder, 'points.txt'), os.path.join(folder, 'out.bin')
    with open(listing, 'w') as f:
        f.writelines(f'{engine} {speed(s):.1f} {PEDALS[c]}\n' for s, c in points)
    command = ['sources', listing, more[0], result, '8', '16'] if more else ['harmonics', listing, result, '2', '12', '0.6']
    subprocess.run([PROGRAM, *command], check=True, stdout=subprocess.DEVNULL)
    a = np.fromfile(result, np.float32).reshape(len(points), -1, K, 3)
    return a[..., 0] + 1j * a[..., 1], a[..., 2]


def usual(engine, folder):
    """The engine with the usual noise in place of its own: what a file has less of by choice is no recording's."""
    path, section, kept = os.path.join(folder, 'engine.txt'), '', []
    for line in open(engine, encoding='utf8'):
        bare = line.split('#')[0].strip()
        section = bare.strip('[]') if bare.startswith('[') else section
        if not (section == 'noise' and '=' in bare or section == 'structure' and bare.replace(' ', '').startswith('gears=')):
            kept.append(line)
    with open(path, 'w', encoding='utf8') as out:
        out.writelines(kept)
    return path


class Channel:
    """The harmonics of a channel, at the points asked for, as rows: what was recorded and what each part of the mix
    has to do with it. The mix, in dB but for the last: the fine response, each source's own, each cylinder's share."""

    def __init__(self, recorded, points, lines, scales):
        rows = []
        for i, p in enumerate(points):
            if p not in recorded:
                continue
            line, _, n = recorded[p]
            f = np.arange(1, K + 1) * speed(p[0]) / 120
            k = np.where((f > 100) & (f < 3300) & (line > 0))[0]
            rows += [(i, h, f[h], line[h] / line[k].max(), np.sqrt(25 / len(k)) / np.sqrt(9 + 150 / n)) for h in k]
        rows = np.array(rows)
        at, k = rows[:, 0].astype(int), rows[:, 1].astype(int)
        self.f, self.target, self.weight = rows[:, 2], rows[:, 3], rows[:, 4]
        self.points, self.which = np.unique(at, return_inverse=True)
        self.exhaust, self.inlet = lines[at, 0, k] / scales[0], lines[at, 1, k] / scales[1]
        self.blows = lines[at, 2:, k] / scales[2]
        self.cylinders = self.blows.shape[1]
        self.fine = hats(self.f, GRID)
        self.own = {s: hats(self.f, knots) for s, knots in COARSE.items()}
        self.parts = np.cumsum([0, len(GRID)] + [len(k) for k in COARSE.values()] + [self.cylinders])

    def start(self):
        level = {'exhaust': -6.0, 'structure': -10.0, 'inlet': -16.0}
        near = 1 + 0.2 * (-1.0) ** np.arange(self.cylinders)
        return np.r_[np.zeros(len(GRID)), np.concatenate([np.full(len(k), level[s]) for s, k in COARSE.items()]), near]

    def split(self, mix):
        return [mix[a:b] for a, b in zip(self.parts[:-1], self.parts[1:])]

    def prior(self):
        """What is expected of a mix before the recordings are looked at: responses that bend little."""
        n, rows, right = self.parts[-1], [], []

        def add(m, place, value=0.0):
            full = np.zeros((len(m), n))
            full[:, place] = m
            rows.append(full)
            right.append(np.full(len(m), value))

        a = self.parts
        one = np.eye(len(GRID))
        add(np.diff(one, 2, axis=0) / BEND, slice(a[0], a[1]))
        add(one / 12, slice(a[0], a[1]))
        for j, level in enumerate((-6, -10, -16)):
            one = np.eye(a[j + 2] - a[j + 1])
            add(np.diff(one, axis=0) / 8, slice(a[j + 1], a[j + 2]))
            add(one / 20, slice(a[j + 1], a[j + 2]), level / 20)
        add(np.eye(self.cylinders) / 0.6, slice(a[4], a[5]), 1 / 0.6)
        return np.vstack(rows), np.concatenate(right)

    def off(self, mix, levels=None, slopes=False):
        """How far the mix is from each recorded harmonic (dB); each point's level, found if not given."""
        fine, e, s, i, near = self.split(mix)
        fine = self.fine @ fine
        ge, gs, gi = (10 ** ((fine + self.own[n] @ v) / 10) for n, v in (('exhaust', e), ('structure', s), ('inlet', i)))
        blows = self.blows @ near
        pe, ps, pi = abs(self.exhaust) ** 2 * ge, abs(blows) ** 2 * gs, abs(self.inlet) ** 2 * gi
        power = pe + ps + pi + 1e-30
        if levels is None:
            levels = np.zeros(len(self.points))
            for w in range(len(levels)):
                m = (self.which == w) & (self.target > 3e-3)
                levels[w] = np.median(10 * np.log10(self.target[m] / power[m]))
                for _ in range(8):
                    d = 10 * np.log10((power[m] * 10 ** (levels[w] / 10) + LEAST) / (self.target[m] + LEAST))
                    levels[w] -= np.mean(np.clip(d, -8, 8))
        heard = power * 10 ** (levels[self.which] / 10)
        off = 10 * np.log10((heard + LEAST) / (self.target + LEAST))
        if not slopes:
            return off, levels
        counts = (heard / (heard + LEAST))[:, None]
        by = [self.fine, self.own['exhaust'] * (pe / power)[:, None], self.own['structure'] * (ps / power)[:, None], self.own['inlet'] * (pi / power)[:, None],
              2 * np.real(np.conj(blows)[:, None] * self.blows) * (gs / power)[:, None] * 10 / np.log(10), np.eye(len(levels))[self.which]]
        return off, levels, np.hstack(by) * counts

    def fit(self):
        mix = self.start()
        expected, value = self.prior()
        levels = self.off(mix)[1]
        n, damp = len(mix), 0.3

        def steady(off):  # (Over 8 dB off a harmonic pulls no harder.)
            a = np.maximum(abs(off), 1e-9)
            return np.where(a < 8, 1.0, np.sqrt(np.maximum(16 * a - 64, 1e-9)) / a) * self.weight

        def cost(mix, levels):
            off = self.off(mix, levels)[0]
            return np.sum((off * steady(off)) ** 2) + np.sum((expected @ mix - value) ** 2)

        now = cost(mix, levels)
        for _ in range(25):
            off, _, slopes = self.off(mix, levels, True)
            w = steady(off)
            A = slopes * w[:, None]
            H, g = A.T @ A, A.T @ (off * w)
            H[:n, :n] += expected.T @ expected
            g[:n] += expected.T @ (expected @ mix - value)
            for _ in range(6):
                d = np.linalg.solve(H + damp * np.diag(np.diag(H) + 1e-3), -g)
                then = cost(mix + d[:n], levels + d[n:])
                if then < now:
                    break
                damp *= 4
            else:
                break
            done, now = now - then < 1e-3 * now, then
            mix, levels, damp = mix + d[:n], levels + d[n:], max(damp / 3, 1e-3)
            if done:
                break
        return mix

    def rms(self, mix):
        off = self.off(mix)[0]
        return np.sqrt(np.mean(np.clip(off, -20, 20) ** 2))


def scales(lines):
    return [np.sqrt(np.mean(abs(x[..., 2:30]) ** 2)) for x in (lines[:, 0], lines[:, 1], lines[:, 2:])]


def text(name, responses, near, spread):
    out = '# What a channel of some recordings makes of the simulated engine: made by tools/microphones.py.\n' + f'name = {name}\n'
    for s in SOURCES:
        out += f'{s} = ' + ' '.join(f'{f:.0f}:{v:.1f}' for f, v in zip(*responses[s])) + '\n'
    return out + 'nearer = ' + ' '.join(f'{v:.3g}' for v in near) + '\n' + f'spread = {spread:g}\n'


def finish(name, path, spread, channel, mix, recorded, points, lines_scale, engine, folder):
    """Carry a fitted channel's responses on over 3300 Hz and to the noise, and write it."""
    fine, e, s, i, near = channel.split(mix)
    within = GRID < 3300
    db = lambda v: 20 * np.log10(v)
    own = lambda n, v: np.interp(np.log(GRID), np.log(COARSE[n]), v)
    # (As `listen::Listener` takes them: the inlet's by the air's density, the structure's by its level.)
    level = 105.0
    section = ''
    for line in open(engine, encoding='utf8'):
        line = line.split('#')[0].strip()
        section = line.strip('[]') if line.startswith('[') else section
        if section == 'structure' and line.replace(' ', '').startswith('level='):
            level = float(line.split('=')[1])
    exhaust = (fine + own('exhaust', e) - db(lines_scale[0]))[within]
    structure = (fine + own('structure', s) - db(lines_scale[2]) - db(2e-5 * 10 ** (level / 20) / 170))[within]
    inlet = (fine + own('inlet', i) - db(lines_scale[1]) - db(RHO))[within]
    top = exhaust[(GRID[within] > 250) & (GRID[within] < 2000)].max()
    f = np.r_[GRID[within], OVER]
    on = lambda v: np.r_[v - top, np.full(len(OVER), v[-6:].mean() - top)]
    r = {'exhaust': [f, on(exhaust)], 'structure': [f, on(structure)], 'inlet': [f, on(inlet)], 'turbo': [f, np.minimum(on(inlet), 0)], 'noise': [NOISE, np.full(len(NOISE), exhaust.mean() - top)]}
    some = [p for p in points if p in recorded]
    some = [some[int(k)] for k in np.linspace(0, len(some) - 1, min(9, len(some)))]
    fs = np.arange(1, K + 1)[None] * np.array([speed(p[0]) for p in some])[:, None] / 120
    at = lambda: np.stack([np.interp(np.log(fs), np.log(r[s][0]), r[s][1]) for s in SOURCES], 1)

    def bands(lines, noise):
        """By third octave: recorded lines and noise; simulated lines, the channel's noise, turbocharger, other noise."""
        out = {}
        for j, p in enumerate(some):
            line, moves, _ = recorded[p]
            heard = abs(lines[j].sum(0)) ** 2
            strong = (fs[j] > 200) & (fs[j] < 3200)
            strong &= line > 1e-2 * line[strong].max()
            gain = np.exp(np.median(np.log(line[strong] / heard[strong])))
            heard = np.where(fs[j] < 3300, heard, (abs(lines[j]) ** 2).sum(0))
            for b in NOISE:
                # (The references end near 12 kHz: what they do not have is not silence.)
                m = (fs[j] > b / 1.14) & (fs[j] < b * 1.14) & held[j]
                if m.any() and fs[j][-1] > b:
                    out.setdefault(b, []).append([line[m].sum() / gain, moves[m].sum() / gain, heard[m].sum(), noise[j, 1, m].sum(), noise[j, 3, m].sum(), noise[j][[0, 2, 4]][:, m].sum()])
        return {b: np.exp(np.median(np.log(np.maximum(v, 1e-30)), 0)) for b, v in out.items()}

    held = np.stack([(recorded[p][0] + recorded[p][1]) > 1e-12 * recorded[p][0].max() for p in some])
    upper = np.where((f > 2000) & (f <= OVER[0]))[0]

    def whole(lines, noise):
        """How far all that is simulated lies over all that is recorded (dB) about each of those points."""
        out = {h: [] for h in upper}
        for j, p in enumerate(some):
            real, ours = recorded[p][0] + recorded[p][1], abs(lines[j].sum(0)) ** 2 + noise[j].sum(0)
            w = (fs[j] > 200) & (fs[j] < 2000)
            for h in upper:
                # (Half way to the next on each side, and no less than 3 %.)
                lo, hi = min(np.sqrt(f[h] * f[h - 1]), f[h] / 1.03), max(np.sqrt(f[h] * f[h + 1]), f[h] * 1.03)
                m = (fs[j] > lo) & (fs[j] < hi) & held[j]
                if m.any():
                    out[h].append(10 * np.log10(ours[m].sum() / ours[w].sum() * real[w].sum() / real[m].sum()))
        return {h: np.median(v) for h, v in out.items() if len(v) >= 3}

    with open(path, 'w', encoding='utf8') as out:
        out.write(text(name, r, near, spread))
    lines, noise = simulate(engine, some, folder, path)
    first = at()
    for _ in range(12):
        d = at() - first
        now = bands(lines * 10 ** (d / 20), noise * 10 ** (d / 10))
        for j, b in enumerate(NOISE):
            if b not in now:
                r['noise'][1][j] = r['noise'][1][max(j - 1, 0)]
                continue
            rl, rn, sl, grain, turbo, other = now[b]
            if b > 3400:  # (All lines together, and no further than their own noise allows; 10 dB under all there is they do not matter.)
                h = len(f) - len(OVER) + np.argmin(abs(OVER - b))
                more = 0.7 * np.clip(min(10 * np.log10(max(rl, 0.1 * (rl + rn)) / sl), 10 * np.log10(0.5 * (rl + rn) / (sl + other))), -6, 6)
                for s in ('exhaust', 'structure', 'inlet'):
                    r[s][1][h] += more
            r['turbo'][1] -= np.exp(-(np.log(f / b) / 0.2) ** 2) * np.clip(10 * np.log10(turbo / (0.25 * rn)), 0, 6)
            r['noise'][1][j] += 0.8 * np.clip(10 * np.log10(max(rn - other - min(turbo, 0.25 * rn), 0.03 * rn) / grain), -10, 10)
        d = at() - first
        for h, over in whole(lines * 10 ** (d / 20), noise * 10 ** (d / 10)).items():
            for s in ('exhaust', 'structure', 'inlet'):
                r[s][1][h] -= 0.5 * np.clip(over, -6, 6)
    with open(path, 'w', encoding='utf8') as out:
        out.write(text(name, r, near, spread))
    now = bands(*simulate(engine, some, folder, path))
    print('   by third octave, simulated against recorded (dB): ' + '  '.join(f'{b:.0f} Hz {10 * np.log10(now[b][2:].sum() / now[b][:2].sum()):+.1f}' for b in sorted(now)))


def main():
    if len(sys.argv) < 4 or any('=' not in a for a in sys.argv[3:]):
        sys.exit('microphones.py <engine.txt> <out folder> <name>=<reference.csv>...')
    engine, out = sys.argv[1:3]
    os.makedirs(out, exist_ok=True)
    asked = {a.split('=')[0]: a.split('=', 1)[1].partition('@') for a in sys.argv[3:]}
    channels = {name: reference(a[0]) for name, a in asked.items()}
    # (Slow part-throttle points are left out: the recordings that have them are of other kinds.)
    points = sorted({p for r in channels.values() for p in r if p[1] in PEDALS and speed(p[0]) > 7200})
    with tempfile.TemporaryDirectory() as folder:
        engine = usual(engine, folder)
        lines, _ = simulate(engine, points, folder)
        size = scales(lines)
        pulse = np.zeros_like(lines)
        pulse[:, 2] = 1
        train, between = [p[0] % 2 == 0 for p in points], [p[0] % 2 == 1 for p in points]
        pick = lambda keep: [p for p, k in zip(points, keep) if k]
        for name, recorded in channels.items():
            say = []
            for x, sc in ((lines, size), (pulse, [1.0, 1.0, 1.0])):
                fitted = Channel(recorded, pick(train), x[train], sc)
                mix = fitted.fit()
                say.append(Channel(recorded, pick(between), x[between], sc).rms(mix))
                if x is lines:
                    channel, best = fitted, mix
            print(f'{name}: at the speeds between, {say[0]:.1f} dB from the recorded harmonics; with no engine, one pulse a cycle, {say[1]:.1f} dB', flush=True)
            finish(name.replace('_', ' ').capitalize(), os.path.join(out, name + '.txt'), float(asked[name][2] or 7), channel, best, recorded, points, size, engine, folder)


main()
