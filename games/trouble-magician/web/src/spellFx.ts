// A local, short-lived overlay. Targets come only from actual HP changes in
// the public event, so a two-player storm never hits one opponent twice.
type Point = {x:number; y:number};
type Path = (t:number) => Point;
type Brush = CanvasRenderingContext2D;
const tau = Math.PI*2;
const unit = (x:number) => Math.min(1, Math.max(0,x));
const fade = (x:number, end=.6) => 1-unit((x-end)/(1-end));
const shift = (p:Point,x:number,y:number) => ({x:p.x+x,y:p.y+y});
const polar = (p:Point,r:number,a:number) => shift(p,r*Math.cos(a),r*Math.sin(a));
const mix = (p:Point,q:Point,t:number) => shift(p,t*(q.x-p.x),t*(q.y-p.y));
const distance = (a:Point,b:Point) => Math.hypot(b.x-a.x,b.y-a.y);
// A given instant has the same particles if the UI is redrawn mid-cast.
function noise(seed:number) {
  const f = Math.sin(seed*215.37+18.3)*43871.464;
  return f-Math.floor(f);
}
function trajectory(a:Point,b:Point,reverse:boolean,compact:boolean): Path {
  if (reverse) return t => shift(a, (compact?42:73)*Math.sin(t*Math.PI), 25*Math.sin(t*tau));
  const length = distance(a,b);
  const side = Math.abs(b.y-a.y) > Math.abs(b.x-a.x);
  // Route long, wrap-around attacks past the intervening portraits.
  const bow = Math.min(compact?34:side?112:54, length*.32);
  return t => {
    const offset = Math.sin(Math.PI*t)*bow;
    return shift(mix(a,b,t), side ? offset : 0, side ? 0 : offset);
  };
}
function line(c:Brush, points:Point[], color:string, width:number) {
  c.beginPath();
  for (const p of points) c.lineTo(p.x,p.y);
  c.lineWidth=width;
  c.strokeStyle=color;
  c.stroke();
}
function halo(c:Brush,p:Point,r:number,color:string) {
  const light=c.createRadialGradient(p.x,p.y,0,p.x,p.y,r);
  // Leave the middle of a large aura clear enough to recognise the face.
  light.addColorStop(0,r>32 ? color+"2c" : color);
  light.addColorStop(.42,color+"82");
  light.addColorStop(1,color+"00");
  c.fillStyle=light;
  c.fillRect(p.x-r,p.y-r,2*r,2*r);
}
function spark(c:Brush,p:Point,r:number,color:string) {
  c.beginPath();
  for (let j=0;j<8;j++) {
    const v=polar(p,r*(j%2 ? .25 : 1),j*tau/8);
    c.lineTo(v.x,v.y);
  }
  c.fillStyle=color;
  c.fill();
}
function flake(c:Brush,p:Point,r:number,a:number) {
  c.beginPath();
  for (let j=0;j<6;j++) {
    const dir=a+j*tau/6, tip=polar(p,r,dir), joint=polar(p,r*.56,dir);
    c.moveTo(p.x,p.y); c.lineTo(tip.x,tip.y);
    for (const sign of [-1,1]) {
      const end=polar(joint,r*.37,dir+sign*.88);
      c.moveTo(joint.x,joint.y); c.lineTo(end.x,end.y);
    }
  }
  c.strokeStyle="#f0ffff";
  c.lineWidth=Math.max(1,r*.155);
  c.stroke();
}
function bolt(c:Brush, path:Path, progress:number, seed:number, width:number) {
  const length=distance(path(0),path(1));
  const count=Math.max(5,Math.ceil(length/12));
  const points=[path(0)];
  for (let i=1;i<count*progress;i++) {
    const p=path(i/count);
    const jag=Math.min(16,length*.105);
    points.push(shift(p,(noise(i+seed)-.5)*jag*2,(noise(i*3+seed)-.5)*jag));
    if (i%4===2 && length>55) {
      const arm=polar(p,12+noise(i)*12,noise(seed+i*5)*tau);
      line(c,[points[i],mix(p,arm,.5),shift(mix(p,arm,.55),6,-6),arm],"#dbcaff",1.1*width);
    }
  }
  points.push(path(progress));
  line(c,points,"#765eff39",13*width);
  line(c,points,"#9f86ff8a",7*width);
  line(c,points,"#ffe290",3.6*width);
  line(c,points,"#fffefa",1.7*width);
}
function blizzard(c:Brush,p:Point,u:number) {
  halo(c,p,55,"#5dcfff");
  // Wind sweeps through the portrait and pushes a shower of flakes down.
  for (let i=0;i<3;i++) {
    const gust=Array.from({length:21},(_,j)=>{
      const t=j/20, a=t*4+u*8+i*2;
      return shift(p,Math.cos(a)*37,Math.sin(a)*10+24*(t-.5)+i*7-10);
    });
    line(c,gust,"#a2dcff9a",4-i);
    line(c,gust,"#f1fdff",1);
  }
  for (let i=0;i<27;i++) {
    const v=(noise(i+6)+u*(.8+noise(i*17)*.7))%1;
    const q=shift(p, (noise(3*i)-.48)*78+Math.cos(i+v*5)*12, v*91-52);
    const r=4+Math.sin(Math.PI*v)*4;
    if(i%3===0) flake(c,q,r,3*u+i);
    else spark(c,q,r*.48,"#f8ffff");
  }
}
function embers(c:Brush,p:Point,u:number,color:string,dragon:boolean) {
  halo(c,p,54,color);
  for (let i=0;i<17;i++) {
    const t=(noise(i)+u*1.45)%1;
    const q=shift(p, (noise(i*3)-.5)*56+Math.cos(i*4+t*6)*7,20-t*66);
    const tip=shift(q,Math.sin(i+t*6)*6,-5-13*(1-t));
    line(c,[q,tip],color+"a0",5*(1-t)+.2);
    line(c,[q,mix(q,tip,.57)],"#ffed9c",2.8*(1-t)+.1);
  }
  if (dragon) for (let i=-1;i<=1;i++) {
    const cut=[shift(p,17+i*11,-25),shift(p,i*11,-8),shift(p,-20+i*11,24)];
    line(c,cut,"#9b152b",6);
    line(c,cut,"#ffedcd",2.4);
  }
}

function flight(c:Brush,path:Path,t:number,id:number,color:string,miss:boolean) {
  if (t<=0 || t>=1.62) return;
  const end=unit(t);
  const leading=path(end);
  c.save();
  c.globalAlpha*=fade(t/1.62,.6);
  if (id===5 && !miss) {
    bolt(c,path,end,Math.floor(t*7),1);
  } else {
    // A tapered tail keeps the direction clear even between adjacent seats.
    const length=distance(path(0),path(1))||160;
    const tail=Math.max(.28,Math.min(.9,108/length));
    const start=Math.max(0,end-tail);
    const trail=Array.from({length:18},(_,i)=>path(start+(end-start)*i/17));
    line(c,trail,color+"44",13);
    line(c,trail,color+"ba",4);
    line(c,trail,"#fffff5",1.2);
    for(let i=0;i<22;i++) {
      const v=(noise(i)+t*1.2)%1;
      const d=polar(path(end-(end-start)*v),v*16,noise(i+4)*tau+t*2);
      if (id===6 && i%4===0) flake(c,d,6*(1-v)+2,t*4+i);
      else spark(c,d,(1-v)*4+.5,i%2?color:"#fffad6");
    }
  }
  halo(c,leading,26,color);
  if (id===6) flake(c,leading,15,t*5);
  else if (id===2) {
    c.fillStyle="#fff6ff";
    c.beginPath();
    c.arc(leading.x,leading.y-1,10,Math.PI,2*Math.PI);
    for(let i=0;i<=4;i++) c.lineTo(leading.x+10-5*i,leading.y+10-i%2*5);
    c.fill();
    for(const dx of [-4,4]) line(c,[shift(leading,dx,-3),shift(leading,dx,0)],"#63169c",2.7);
  } else if(id===7 || id===1) {
    halo(c,leading,15,"#fff288");
    halo(c,leading,9,"#ffffff");
  } else spark(c,leading,12,"#fffcee");
  c.restore();
}

function impact(c:Brush,p:Point,u:number,id:number,color:string,miss:boolean) {
  if (u<0 || u>=1) return;
  c.save();
  c.globalAlpha*=fade(u,.47)*(.7+.3*fade(u*5));
  if (miss) {
    halo(c,p,47,"#ff424b");
    for (let i=0;i<8;i++) {
      const a=i*tau/8;
      line(c,[polar(p,8+u*24,a),polar(p,18+u*39,a+.11),polar(p,25+u*41,a)],"#ff9980",2.4);
    }
  } else if(id===5) {
    halo(c,p,46,"#af8fff");
    const top=shift(p,16,-Math.min(69,p.y-4));
    bolt(c,t=>mix(top,p,t),1,Math.floor(u*6),1.22);
    for(let i=0;i<3;i++){
      const a=i*tau/3+u*3;
      bolt(c,t=>polar(p,38*t,a),1,i+Math.floor(u*6),.56);
    }
  } else if(id===6) blizzard(c,p,u);
  else if(id===1 || id===7) embers(c,p,u,color,id===1);
  else halo(c,p,45,color);
  // Short radial sparks mark the exact moment the hearts change.
  for(let i=0;i<18;i++) {
    const a=tau*noise(i), d=(15+noise(2*i)*50)*Math.sqrt(u);
    const q=polar(p,6+d,a);
    if(i%3===0) spark(c,q,6*(1-u),"#fffacf");
    else line(c,[q,polar(q,11*(1-u),a)],i%2?color:"#ffffe5",1.8*(1-u));
  }
  c.restore();
}
function blessing(c:Brush,p:Point,t:number,id:number,color:string) {
  c.save();
  c.globalAlpha*=unit(t*5)*fade(t,.68)*.86;
  halo(c,p,42,color);
  for(let i=0;i<18;i++) {
    const v=(noise(i)+t)%1;
    const q=shift(p,Math.sin(4*i+v*3)*28,32-66*v);
    const r=Math.sin(Math.PI*v)*6;
    if (id===8 && i%2) {
      c.beginPath();
      c.arc(q.x,q.y,r,0,tau);
      c.strokeStyle="#a3ffe5";
      c.lineWidth=1.5; c.stroke();
      spark(c,shift(q,-r*.4,-r*.4),2,"#ffffff");
    } else if(id===4 && i%4===0) {
      const a=.6*Math.sin(v*8+i);
      const end=polar(q,r*2,a-1.1);
      line(c,[q,end],"#ffe5a7",r*.8+.1);
      line(c,[polar(q,-3,a-1.1),end],"#fff8cf",1);
      for(let j=1;j<4;j++) line(c,[mix(q,end,j/5),polar(mix(q,end,j/5),4,a-.15)],"#fff8cf",1);
    } else spark(c,q,r,i%2?"#fffcea":color);
  }
  if(id===3) {
    const q=shift(p,-10,12-25*t);
    c.fillStyle="#fff0bd";
    c.beginPath();
    c.arc(q.x,q.y,14,-1.35,.65,true);
    c.arc(q.x+7,q.y-3,12.6,1.22,4.39);
    c.fill();
  }
  c.restore();
}

const magic = ["","#ff5532","#be83ff","#ffacdc","#f3b849","#ffca4b","#53cbff","#ff702b","#41dfac"];
let cancel: (()=>void) | undefined;

export function playSpellEffects() {
  cancel?.();
  const glyph=document.querySelector<HTMLElement>(".spell-head.fresh .cast-feedback");
  const caster=glyph?.closest<HTMLElement>(".spell-head");
  const seats=caster?.closest<HTMLElement>(".seats,.replay-stage");
  if (!caster || !seats || !glyph || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const id=Number(glyph.dataset.spell);
  const miss=glyph.classList.contains("failure");
  const targets=miss ? [caster] : [...seats.querySelectorAll<HTMLElement>(".spell-head.hurt")];
  const potion=caster.classList.contains("heal");
  const color=magic[id];
  // Minified styles may express the same time as 2.45s or 2450ms.
  const cssTime=getComputedStyle(seats).getPropertyValue("--cast-time").trim();
  const duration=parseFloat(cssTime)*(cssTime.endsWith("ms") ? 1 : 1000);
  const elapsed=-parseFloat(caster.style.getPropertyValue("--elapsed"));
  if(!color || !(duration>elapsed)) return;
  const canvas=document.createElement("canvas");
  const ctx=canvas.getContext("2d");
  if (!ctx) return;
  canvas.className="spell-canvas"+(document.documentElement.dataset.scene==="blood"?" moon-fx":"");
  canvas.setAttribute("aria-hidden","true");
  seats.prepend(canvas);

  let src:Point, paths:Path[]=[];
  const layout=()=>{
    const box=canvas.getBoundingClientRect();
    const compact=seats.classList.contains("replay-stage");
    const scale=Math.min(1.15,Math.max(.45,caster.getBoundingClientRect().width/(compact?62:46)));
    const ratio=Math.min(2,window.devicePixelRatio);
    canvas.width=Math.round(box.width*ratio);
    canvas.height=Math.round(box.height*ratio);
    ctx.setTransform(scale*ratio,0,0,scale*ratio,0,0);
    ctx.lineCap="round"; ctx.lineJoin="round";
    const center=(head:HTMLElement)=>{
      const b=head.getBoundingClientRect();
      return {x:(b.left-box.left+b.width/2)/scale,y:(b.top-box.top+b.height/2)/scale};
    };
    src=center(caster);
    paths=targets.map(head=>trajectory(src,center(head),miss,compact));
  };
  const resize=new ResizeObserver(layout);
  resize.observe(seats);
  resize.observe(caster);
  layout();
  const start=performance.now()-elapsed;
  let frame=0, last=-Infinity;
  function stop() {
    cancelAnimationFrame(frame);
    resize.disconnect();
    canvas.remove();
    if (cancel===stop) cancel=undefined;
  }
  cancel=stop;
  function draw(c:Brush,now:number) {
    const t=unit((now-start)/duration);
    if (!canvas.isConnected || t===1) return stop();
    frame=requestAnimationFrame(time=>draw(c,time));
    if(now-last<1000/48) return;
    last=now;
    c.clearRect(0,0,canvas.width*3,canvas.height*3);
    const flightTime=(t-.1)/.29;
    const after=(t-.39)/.61;
    // Keep the source alight during flight, even after the turn moves on.
    c.save();
    c.globalAlpha=unit(t*13)*fade(t,miss ? .25 : .48);
    c.save();
    c.globalAlpha*=.48;
    halo(c,src,40,miss && after>=0?"#ff4937":color);
    c.restore();
    for (let i=0;i<15;i++) {
      const v=(i/15+t*.95)%1;
      const p=polar(src,23+7*Math.sin(v*19),v*tau);
      spark(c,p,(i%3===0?6:3)*(.8+.2*Math.sin(t*8+i)),i%3?color:"#fffeef");
    }
    c.restore();
    if (!miss && [3,4,8].includes(id)) blessing(c,src,t,id,color);
    for(const path of paths) {
      const beam=miss && flightTime>.5?"#ff625a":color;
      flight(c,path,flightTime,id,beam,miss);
      impact(c,path(1),after,id,beam,miss);
      if (!miss && id===2 && potion && after>0 && after<.85) {
        const v=unit(after/.83);
        c.save();
        c.globalAlpha=fade(v,.83);
        for (let i=0;i<8;i++) {
          const q=path(1-unit(v-i*.02));
          halo(c,q,10-i,"#7bffc8");
        }
        spark(c,path(1-v),7,"#ecfff4");
        c.restore();
      }
    }
  }
  draw(ctx,performance.now());
}
