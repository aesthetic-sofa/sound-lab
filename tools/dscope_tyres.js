// node dscope_tyres.js <file.dscope> <lap index> <out.csv>: the speed (km/h) and each tyre's loaded radius rate (m/s) and load (N) by time,
// every sample of the log: what the road puts into the tyres (kerbs).
const fs=require('fs');const [file,idx,out]=process.argv.slice(2);
const fd=fs.openSync(file,'r');const hd=Buffer.alloc(12);fs.readSync(fd,hd,0,12,0);const n=hd.readUInt32LE(8);
const hb=Buffer.alloc(n);fs.readSync(fd,hb,0,n,12);const h=JSON.parse(hb.toString());let off=12+n;
const wheels=['fl','fr','rl','rr'];
for(let i=0;i<h.laps.length;i++){const l=h.laps[i],N=l.samples;
  if(i==+idx){const rd=(o,len)=>{const b=Buffer.alloc(len);fs.readSync(fd,b,0,len,o);return b;};
    const tb=rd(off,8*N);const cols=[];const vj=l.columns.findIndex(c=>(h.channels[c]??c)==='chassis.v_long');if(vj<0){console.error('missing chassis.v_long');process.exit(1);}const vb=rd(off+16*N+4*N*vj,4*N);
    for(const w of wheels)for(const name of [`chassis.corners.${w}.loaded_radius_dot`,`tyres.${w}.f_z`]){const j=l.columns.findIndex(c=>(h.channels[c]??c)===name);if(j<0){console.error('missing',name);process.exit(1);}cols.push(rd(off+16*N+4*N*j,4*N));}
    const rows=['t,speed,'+wheels.map(w=>`${w}_rate,${w}_load`).join(',')];
    for(let k=0;k<N;k++)rows.push([(tb.readDoubleLE(8*k)-tb.readDoubleLE(0)).toFixed(4),(3.6*vb.readFloatLE(4*k)).toFixed(1),...cols.map((b,c)=>c%2?b.readFloatLE(4*k).toFixed(0):b.readFloatLE(4*k).toFixed(4))].join(','));
    fs.writeFileSync(out,rows.join('\n')+'\n');console.error('lap',i,'samples',N,'step',((tb.readDoubleLE(8*(N-1))-tb.readDoubleLE(0))/(N-1)).toFixed(5));}
  off+=16*N+4*N*l.columns.length;}
