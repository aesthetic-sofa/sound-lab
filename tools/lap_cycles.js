// node lap_cycles.js <lap.csv> <rate> <cycles.csv> <feed.csv>: a lap's engine cycles (two turns of the crank each) as
// sample marks of a sound made from it at that rate, and the lap as a timing feed, so that what measures a recording
// (its cycles and its feed) can measure the sound made from the lap.
const fs=require('fs');const [lap,rate,cyclesOut,feedOut]=process.argv.slice(2);
const rows=fs.readFileSync(lap,'utf8').trim().split('\n').slice(1).map(l=>l.split(',').map(Number));
const feed=['t,rpm,throttle,brake,gear,speed'];
for(let k=0;k<rows.length;k+=5){const r=rows[k];feed.push([r[0].toFixed(3),r[1].toFixed(0),r[2].toFixed(0),r[3]>1?100:0,r[4],r[8].toFixed(1)].join(','));}
fs.writeFileSync(feedOut,feed.join('\n')+'\n');
// The crank's turns by time (rpm running straight from one row to the next), and the time of every second turn.
const marks=[];let turns=0,next=0;
for(let k=0;k+1<rows.length;k++){const [t0,n0]=rows[k],[t1,n1]=rows[k+1];const dt=t1-t0,a=n0/60,b=(n1-n0)/60/dt;
  const end=turns+a*dt+0.5*b*dt*dt;
  while(next<=end){const need=next-turns;const x=Math.abs(b)<1e-9?need/a:(-a+Math.sqrt(a*a+2*b*need))/b;marks.push([t0+x,k]);next+=2;}
  turns=end;}
const out=['mark,t,rpm,fit,level,feed_rpm,throttle,brake'];
for(let i=0;i+1<marks.length;i++){const [t,k]=marks[i];const rpm=120/(marks[i+1][0]-t);out.push([(t*rate).toFixed(2),t.toFixed(5),rpm.toFixed(1),1,0,rpm.toFixed(1),rows[k][2].toFixed(0),rows[k][3]>1?100:0].join(','));}
fs.writeFileSync(cyclesOut,out.join('\n')+'\n');console.error(marks.length,'cycles;',feed.length-1,'feed rows');
