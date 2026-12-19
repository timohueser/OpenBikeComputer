import vocabulary from '../query/lexicon/kinds.json' with {type:'json'};
import marks from '../query/marks.json' with {type:'json'};
import qualifiers from './qualifiers.json' with {type:'json'};
import cuisines from './cuisines.json' with {type:'json'};
import {editDistance,norm} from './text.mjs';

const categories=new Map();
for(const per of [cuisines,...Object.values(vocabulary.terms)])
  for(const [kind,terms] of Object.entries(per))
    for(const term of terms) if(!categories.has(norm(term))) categories.set(norm(term),kind);

export const cuisineOf=text=>Object.keys(cuisines).find(k=>cuisines[k].includes(norm(text)));
export const kindOf=text=>categories.get(norm(text));

function correction(key,compound=false) {
  // One typo in a whole word. A tie across categories is not evidence for either.
  if(key.length<5 || !(compound?/^[a-z]+(?: [a-z]+)?$/:/^[a-z]+$/).test(key))return;
  // One edit cannot touch both ends of a word this long.
  const start=key.slice(0,2), end=key.slice(-2);
  let found;
  for(const [term,kind] of categories) {
    if(term.length<5 || Math.abs(term.length-key.length)>1 || term.includes(' ')!==key.includes(' '))continue;
    if(!term.startsWith(start) && !term.endsWith(end))continue;
    if(editDistance(key,term)!==1)continue;
    if(found && found!==kind)return;
    found=kind;
  }
  return found;
}

const near=new Set(qualifiers.near), at=new Set(qualifiers.at);
const here=new Set(qualifiers.here.map(norm)), next=new Set(qualifiers.next);
const endpoints=new Map(Object.entries(qualifiers.endpoint).map(([term,part])=>[norm(term),part]));
const sections=new Map(Object.entries(qualifiers.routeSection).map(([term,part])=>[norm(term),part]));
const linkLength=Math.max(...[...near,...at].map(link=>link.split(' ').length));
const places=(kind,where)=>({type:'places',what:[kind],...(where && {where})});

const days=new Map();
for(const {nouns,number,ordinal} of marks.days)for(const noun of nouns) {
  for(const [n,terms] of Object.entries(number))for(const word of terms)days.set(norm(noun+' '+word),Number(n));
  for(const [n,terms] of Object.entries(ordinal))for(const word of terms)days.set(norm(word+' '+noun),Number(n));
}
const halves={
  before:['first half','erste halfte','premiere moitie','prima meta'],
  after:['second half','last half','zweite halfte','deuxieme moitie','seconde moitie','seconda meta'],
};

// A model fallback can keep the day but silently lose the half.
export function missedDayHalf(text,where) {
  if(!where?.day || where.along)return false;
  const phrase=' '+norm(text)+' ';
  return Object.entries(halves).some(([side,terms])=>
    where[side]?.part!=='middle' && terms.some(term=>phrase.includes(' '+term+' ')));
}

function dayHalf(phrase) {
  for(const [side,terms] of Object.entries(halves))for(const term of terms) {
    let rest;
    if(phrase.startsWith(term+' '))rest=phrase.slice(term.length+1).replace(/^(?:of the|of|du|del|des|von) /,'');
    else if(phrase.endsWith(' '+term))rest=phrase.slice(0,-term.length-1);
    else continue;
    const day=days.get(rest) ?? numericDay(rest);
    if(day)return {where:{day,[side]:{day,part:'middle'}}};
  }
}

function section(text) {
  const key=norm(text);
  if(qualifiers.startPoint.includes(key))return {where:{scope:'route',part:'start'}};
  if(key==='first leg' || key==='the first leg')return {where:{day:1}};
  const phrase=key.replace(/^(?:on the|in the|auf dem|auf der|aufm|im|en|sur le|sur la|nel|nella|sul|sulla|lungo) /,'');
  const half=!/[-−]\s*\d/u.test(text) && dayHalf(phrase);
  if(half)return half;
  const explicit=sections.get(key) ?? sections.get(phrase);
  if(explicit)return {where:{scope:'route',part:explicit,section:true}};
  const split=phrase.lastIndexOf(' ');
  if(split<0 || !qualifiers.section.includes(phrase.slice(split+1)))return;
  const edge=phrase.slice(0,split);
  const part=qualifiers.first.includes(edge)?'start':qualifiers.last.includes(edge)?'end':null;
  if(part)return {where:{scope:'route',part,section:true}};
}

function numericDay(text) {
  const day=/^([\p{L}]+)\s*([1-9]\d?)$/iu.exec(text);
  if(day && (/^[dtjg]$/i.test(day[1]) || qualifiers.day.includes(norm(day[1]))))
    return Number(day[2]);
}

// Only consume a complete modifier. In particular, keep house numbers and
// unrecognized constraints on the ordinary name/model path.
function numeric(text) {
  if(!/\d/.test(text))return;
  const day=numericDay(text);
  if(day)return {where:{day}};
  const mark=/^km\s*(\d+(?:[.,]\d+)?)$/i.exec(text);
  const distance=/^([^\d]+?\s+)?(\d+(?:[.,]\d+)?)\s*([\p{L}\p{M}]+)(?:\s+([^\d]+))?$/u.exec(text);
  if(!mark && !distance)return;
  let [,prefix,number,unit,suffix]=distance || [null,null,mark[1],'km'];
  // French puts the qualifier between the number and unit ("3 prochains km").
  if(suffix && qualifiers.kilometres.includes(norm(suffix))) [unit,suffix]=[suffix,unit];
  const metres=qualifiers.metres.includes(norm(unit));
  if(!metres && !qualifiers.kilometres.includes(norm(unit)))return;
  const value=Number(number.replace(',','.'))/(metres?1000:1);
  if(!(value>0 && value<=100000))return;
  const amount={value,unit:'km'};
  if(mark)return {where:{along:{ref:'km',at:amount}}};
  const words=[prefix,suffix].filter(Boolean);
  if(!words.length)return {where:{scope:'here'},radius:amount};
  if(words.length!==1 || !/^[\p{L}\p{M}'’\s]+$/u.test(words[0]))return;
  const key=norm(words[0]);
  if(here.has(key) || qualifiers.radius.includes(key))return {where:{scope:'here'},radius:amount};
  if(qualifiers.first.includes(key))return {where:{along:{ref:'start',to:amount}}};
  if(qualifiers.last.includes(key) || qualifiers.beforeEnd.some(t=>norm(t)===key))
    return {where:{along:{ref:'end',to:amount}}};
  if(next.has(key))return {where:{along:{ref:'here',to:amount}}};
}

// Offsets are half-open UTF-16 ranges in the original text, including internal whitespace.
export function* readings(text) {
  const words=[...text.matchAll(/\S+/gu)], n=words.length;
  if(!n)return;
  const span=(i,j)=>[words[i].index,words[j-1].index+words[j-1][0].length];
  const slice=(i,j)=>text.slice(...span(i,j));
  const exact=kindOf(text), kind=exact || correction(norm(text));
  if(kind)yield {kind,category:span(0,n),corrected:!exact};
  for(let i=1;i<n;i++) {
    const left=slice(0,i), right=slice(i,n);
    const head=kindOf(left), tail=kindOf(right);
    for(const [modifier,term,exact,category] of [[right,left,head,span(0,i)],[left,right,tail,span(i,n)]]) {
      const filters=numeric(modifier) || (exact && section(modifier));
      if(!filters)continue;
      const kind=exact || correction(norm(term),true);
      if(kind)yield {kind,category,filters,corrected:!exact};
    }
    if(tail) {
      const prefix=norm(left).replace(/^(?:der|die|das|le|la|il|lo) /,'');
      if(next.has(prefix) || here.has(prefix))
        yield {kind:tail,category:span(i,n),scope:next.has(prefix)?'next':'here'};
      yield {kind:tail,category:span(i,n),place:span(0,i)};
    }
    if(head && here.has(norm(right)))yield {kind:head,category:span(0,i),scope:'here'};
    const part=head && i===n-1 && endpoints.get(norm(right));
    if(part)yield {kind:head,category:span(0,i),scope:part};
    let start=i, relation;
    for(let j=Math.min(n-1,i+linkLength);j>i;j--) {
      const link=norm(slice(i,j));
      if(near.has(link)||at.has(link)) {
        relation=near.has(link)?'near':'at';
        start=j;
        break;
      }
    }
    const subject=head?{kind:head,category:span(0,i)}:{name:span(0,i)};
    yield {...subject,place:span(start,n),relation};
  }
}

// An exact category + locality outranks a speculative name + locality in either order.
export function interpret(text,{known=()=>false,continues,whole,prefix,routed}={}) {
  const literal={type:'place',name:text};
  const candidates=[...readings(text)];
  const categories=candidates.filter(r=>r.kind);
  const names=prefix ? [] : candidates.filter(r=>r.name);
  for(const reading of [...categories,...names]) {
    const {kind,place,scope,name,corrected}=reading;
    let request;
    if(reading.filters) {
      request={...places(kind),...reading.filters};
    } else if(place) {
      const anchor={name:text.slice(...place)};
      if((name && !known(text.slice(...name))) || !known(anchor.name,true))continue;
      request=kind ? places(kind,{near:[anchor]}) : {type:'place',name:text.slice(...name),near:anchor};
    } else if(scope==='start' || scope==='end') {
      if(!routed && (prefix || known(text.slice(reading.category[1]).trim(),true)))continue;
      request=places(kind,{scope:'route',part:scope,...scope==='start' && {section:true}});
    } else if(scope==='next' && routed) {
      // Same provisional look-ahead as the planner's Ahead of me control.
      request=places(kind,{along:{ref:'here',from:{value:0,unit:'km'},to:{value:20,unit:'km'}}});
    } else request=places(kind,scope && {scope:'here'});
    const compoundPrefix=!whole && prefix && place && !reading.relation && !continues();
    if(!whole && !compoundPrefix)return {request,reading};
    if(corrected || place || scope || reading.filters || known(text,true))
      return {request:literal,reading,alternatives:[request]};
    return {request,reading,alternatives:[literal]};
  }
  return {request:literal};
}
