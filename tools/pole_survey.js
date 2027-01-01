// What each pole lap holds for the bank, from the timing feed alone (no
// audio is fetched): the lap's time, its lowest rpm and the seconds it
// spends at low revs.
//   node pole_survey.js <out folder> <session key>:<driver number>:<name> ...
// Keeps each lap's car data as <out folder>/<name>_car.json and its feed
// as <name>_feed.csv (t in s from the lap's start).
const fs = require('fs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function get(url) {
  for (let k = 0; k < 5; k++) {
    const r = await fetch(url);
    if (r.ok) return r.json();
    await sleep(3000 * (k + 1));
  }
  throw new Error('no answer: ' + url);
}
(async () => {
  const [, , out, ...laps] = process.argv;
  fs.mkdirSync(out, { recursive: true });
  console.log('lap'.padEnd(16), 'time'.padStart(8), 'lowest rpm'.padStart(11), 'under 9000'.padStart(11), 'under 8000'.padStart(11), 'under 7000'.padStart(11), 'part throttle'.padStart(14), 'off'.padStart(7));
  for (const spec of laps) {
    const [key, driver, name] = spec.split(':');
    const all = (await get(`https://api.openf1.org/v1/laps?session_key=${key}&driver_number=${driver}`)).filter((l) => l.lap_duration && l.date_start);
    await sleep(1200);
    if (!all.length) { console.log(name.padEnd(16), 'no laps'); continue; }
    const best = all.reduce((a, b) => (b.lap_duration < a.lap_duration ? b : a));
    const t0 = Date.parse(best.date_start);
    const iso = (ms) => new Date(ms).toISOString().replace('Z', '');
    const car = await get(`https://api.openf1.org/v1/car_data?session_key=${key}&driver_number=${driver}&date>=${iso(t0 - 5000)}&date<${iso(t0 + best.lap_duration * 1000 + 5000)}`);
    await sleep(1200);
    fs.writeFileSync(`${out}/${name}_car.json`, JSON.stringify(car));
    const rows = car.map((r) => [(Date.parse(r.date) - t0) / 1000, r.rpm, r.throttle, r.brake, r.n_gear, r.speed]).filter((r) => r[1] > 0).sort((a, b) => a[0] - b[0]);
    fs.writeFileSync(`${out}/${name}_feed.csv`, 't,rpm,throttle,brake,gear,speed\n' + rows.map((r) => [r[0].toFixed(3), r[1], r[2] > 100 ? '' : r[2], r[3], r[4], r[5]].join(',')).join('\n') + '\n');
    // Seconds by what holds between one sample and the next, within the lap.
    const within = rows.filter((r) => r[0] >= 0 && r[0] <= best.lap_duration);
    let under = [0, 0, 0], part = 0, off = 0;
    for (let i = 0; i + 1 < within.length; i++) {
      const dt = Math.min(within[i + 1][0] - within[i][0], 0.5);
      [9000, 8000, 7000].forEach((lim, k) => { if (within[i][1] < lim) under[k] += dt; });
      if (within[i][2] > 5 && within[i][2] < 95) part += dt;
      if (within[i][2] <= 5) off += dt;
    }
    const s = (v) => (v.toFixed(1) + ' s').padStart(11);
    console.log(name.padEnd(16), best.lap_duration.toFixed(3).padStart(8), String(Math.min(...within.map((r) => r[1]))).padStart(11), s(under[0]), s(under[1]), s(under[2]), (part.toFixed(1) + ' s').padStart(14), (off.toFixed(1) + ' s').padStart(7), ' lap', best.lap_number, best.date_start.slice(11, 23));
  }
})().catch((e) => { console.error(e.message); process.exit(1); });
