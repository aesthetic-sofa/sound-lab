// The timing feed's car data as a feed file: t,rpm,throttle,brake,gear,speed
// with t in s from the given moment.
//   node openf1_feed.js <car_data.json> <origin, ISO time> <out.csv>
const fs = require('fs');
const [, , src, origin, out] = process.argv;
const t0 = Date.parse(origin);
const rows = JSON.parse(fs.readFileSync(src, 'utf8'))
  .map((r) => [(Date.parse(r.date) - t0) / 1000, r.rpm, r.throttle, r.brake, r.n_gear, r.speed])
  .filter((r) => Number.isFinite(r[0]) && r[1] > 0)
  .sort((a, b) => a[0] - b[0]);
// (The feed says 104 for a throttle it does not know.)
const lines = rows.map((r) => [r[0].toFixed(3), r[1], r[2] > 100 ? '' : r[2], r[3], r[4], r[5]].join(','));
fs.writeFileSync(out, 't,rpm,throttle,brake,gear,speed\n' + lines.join('\n') + '\n');
console.log(rows.length, 'samples from', rows[0][0].toFixed(1), 'to', rows[rows.length - 1][0].toFixed(1), 's; rpm', Math.min(...rows.map((r) => r[1])), 'to', Math.max(...rows.map((r) => r[1])));
