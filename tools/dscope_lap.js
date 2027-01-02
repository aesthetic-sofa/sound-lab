// node dscope_lap.js <file.dscope> <lap index> <out.csv> [every=1]: a lap's engine speed and pedals by time (every
// so many samples of the log), and how far the
// lowest point of the plank and keels is off the ground (mm; under nought it is in the ground; empty if not logged),
// the final drive's turns a second (the driven wheels'; empty if not logged), and the engine's own demand (0 to 1).
const fs=require('fs');const [file,idx,out,everyArg]=process.argv.slice(2);const every=Math.max(1,+(everyArg??1));
const fd=fs.openSync(file,'r');const hd=Buffer.alloc(12);fs.readSync(fd,hd,0,12,0);const n=hd.readUInt32LE(8);
const hb=Buffer.alloc(n);fs.readSync(fd,hb,0,n,12);const h=JSON.parse(hb.toString());let off=12+n;
const want=['driveline.n_crankshaft','driver.throttle_pedal','driver.brake_pedal','master.gear','powerunit.ice.torque','powerunit.ice.max_torque','powerunit.mguk.power','chassis.v_long','driveline.n_final','powerunit.ice.normalised_demand'];
for(let i=0;i<h.laps.length;i++){const l=h.laps[i],N=l.samples;
  if(i==+idx){const rd=(o,len)=>{const b=Buffer.alloc(len);fs.readSync(fd,b,0,len,o);return b;};
    const tb=rd(off,8*N);const t=Array.from({length:N},(_,k)=>tb.readDoubleLE(8*k));
    const col={};for(const w of want){const j=l.columns.findIndex(c=>(h.channels[c]??c)===w);if(j<0){console.error('missing',w);continue;}const b=rd(off+16*N+4*N*j,4*N);col[w]=Array.from({length:N},(_,k)=>b.readFloatLE(4*k));
      const u=h.units?.[l.columns[j]]??h.units?.[h.channels.indexOf(w)];console.error(w,'unit',u,'min',Math.min(...col[w]).toFixed(1),'max',Math.max(...col[w]).toFixed(1));}
    // The lowest of chassis.spine.grounding.<point>.height (m).
    const pts=l.columns.map((c,j)=>[h.channels[c]??c,j]).filter(([c])=>/^chassis\.spine\.grounding\..*\.height$/.test(c));
    const hs=pts.map(([c,j])=>rd(off+16*N+4*N*j,4*N));
    const low=k=>hs.length?(1000*Math.min(...hs.map(b=>b.readFloatLE(4*k)))).toFixed(2):'';
    if(hs.length){let n=0,mn=1e9;for(let k=0;k<N;k++){const v=+low(k);if(v<=0)n++;if(v<mn)mn=v;}console.error('grounding points',pts.map(p=>p[0].split('.')[3]).join(' '),'lowest',mn.toFixed(1),'mm; samples on the ground',n);}
    const rows=['t,rpm,throttle,brake,gear,torque,max_torque,mguk,speed,ground,final,demand'];
    for(let k=0;k<N;k+=every)rows.push([(t[k]-t[0]).toFixed(4),(col[want[0]][k]*30/Math.PI).toFixed(1),(100*col[want[1]][k]).toFixed(1),(100*col[want[2]][k]).toFixed(1),col[want[3]][k].toFixed(0),col[want[4]][k].toFixed(1),col[want[5]][k].toFixed(1),col[want[6]][k].toFixed(0),(3.6*col[want[7]][k]).toFixed(1),low(k),col[want[8]]?(col[want[8]][k]/(2*Math.PI)).toFixed(3):'',col[want[9]]?col[want[9]][k].toFixed(4):''].join(','));
    fs.writeFileSync(out,rows.join('\n')+'\n');console.error('lap',i,'time',l.time,'samples',N,'dt',((t[N-1]-t[0])/(N-1)).toFixed(4));}
  off+=16*N+4*N*l.columns.length;}
