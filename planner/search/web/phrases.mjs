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
const rider=new Set(qualifiers.rider.map(norm));
const proximity=[...near,'proche','proche du','a proximite de','a proximite du','autour du','aux abords de',
  'in zona','zona','nei dintorni del','nei dintorni della','nelle vicinanze di','nelle vicinanze della',
  'in der nahe des','nahe dem','nah bei','nah an','am','au','al','alla'];
const routeTail=/ (?:of the route|der route|der strecke|der tour|du parcours|du trajet|du trace|del giro|del percorso)$/;
const beforeEnd=new Set(qualifiers.beforeEnd.map(norm));
const within=qualifiers.within.toSorted((a,b)=>b.length-a.length);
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

// Resolve explicit route references only after checking mapped names and addresses.
export function planSearch(text,{startDate,plan}) {
  const key=norm(text), phrase=' '+key+' ';
  const overnight=kindOf(key.match(/^(.+?) (?:near|by|at) (?:the )?first overnight stop$/)?.[1] ?? '');
  if(overnight) {
    if(plan?.days?.length>1 && plan.days[0].number===1)return places(overnight,{day:1,part:'end'});
    return {notice:'Set a first overnight stop on the route to search near it.'};
  }
  const climb=kindOf(key.match(/^(.+?) (?:before (?:the )?first climb|vor dem ersten anstieg|avant la premiere montee|prima della prima salita)$/)?.[1] ?? '');
  if(climb) {
    const first=plan?.segments?.find(s=>s.kind==='climb');
    if(!first)return {notice:'No climb was found in the route profile.'};
    if(first.from<=0)return {notice:'The first climb starts at the beginning of the route.'};
    return places(climb,{along:{ref:'km',to:{value:first.from,unit:'km'}}});
  }
  // A date can locate the end of today's ride, but cannot identify a campsite.
  const term=marks.day['today end'].find(t=>phrase.includes(' '+t+' '));
  if(!term)return;
  const kind=kindOf(phrase.replace(' '+term+' ',' '));
  if(kind && startDate)return places(kind,{day:'today',part:'end'});
  return {notice:'Which day or stop do you mean? Try “near the end of day 2” or name a place.'};
}

// A model fallback can keep the day but silently lose the half.
export function missedDayHalf(text,where) {
  if(!where?.day || where.along)return false;
  const phrase=' '+norm(text)+' ';
  return Object.entries(halves).some(([side,terms])=>
    where[side]?.part!=='middle' && terms.some(term=>phrase.includes(' '+term+' ')));
}

function daySection(phrase) {
  for(const [side,terms] of Object.entries(halves))for(const term of terms) {
    let rest;
    if(phrase.startsWith(term+' '))rest=phrase.slice(term.length+1).replace(/^(?:of the|of|du|del|des|von) /,'');
    else if(phrase.endsWith(' '+term))rest=phrase.slice(0,-term.length-1);
    else continue;
    const day=days.get(rest) ?? numericDay(rest);
    if(day)return {where:{day,[side]:{day,part:'middle'}}};
  }
  const edge=/^(?:(?:near|by|at|around|am|au|al) )?(?:the )?(.+?) (?:of|von|du|del) (.+)$/.exec(phrase);
  if(edge) {
    const part=endpoints.get(edge[1]), day=days.get(edge[2]) ?? numericDay(edge[2]);
    if(part && day)return {where:{day,part}};
  }
}

function section(text) {
  const key=norm(text);
  if(days.has(key))return {where:{day:days.get(key)}};
  if(qualifiers.startPoint.includes(key))return {where:{scope:'route',part:'start'}};
  if(key==='the first leg')return {where:{day:1}};
  if(sections.has(key))return {where:{scope:'route',part:sections.get(key),section:true}};
  const nearby=key.replace(/^(?:(?:le|la|les) plus |tout |piu |direkt )/,'').replace(/^vicina /,'vicino ');
  if(nearby!==key && here.has(nearby))return {where:{scope:'here'}};
  for(const link of proximity)if(nearby.startsWith(link+' ')) {
    const target=nearby.slice(link.length+1);
    if(rider.has(target))return {where:{scope:'here'}};
    const part=endpoints.get(target);
    if(part)return {where:{scope:'route',part}};
  }
  if(/\s/u.test(text) && endpoints.has(key))return {where:{scope:'route',part:endpoints.get(key)}};
  const phrase=key.replace(/^(?:on the|in the|auf dem|auf der|auf den|aufm|im|en|sur le|sur la|sur les|dans les|le long du|nel|nei|negli|nella|sul|sulla|lungo il|lungo l|lungo) /,'');
  const day=!/[-−]\s*\d/u.test(text) && daySection(phrase);
  if(day)return day;
  const section=phrase.replace(routeTail,'');
  const explicit=sections.get(phrase) ?? sections.get(key.replace(routeTail,'')) ?? sections.get(section);
  if(explicit)return {where:{scope:'route',part:explicit,section:true}};
  const split=section.lastIndexOf(' ');
  if(split<0 || !qualifiers.section.includes(section.slice(split+1)))return;
  const edge=section.slice(0,split);
  const part=qualifiers.first.includes(edge)?'start':qualifiers.last.includes(edge)?'end':null;
  if(part)return {where:{scope:'route',part,section:true}};
}

function numericDay(text) {
  const day=/^([\p{L}]+)\s*([1-9]\d?)$/iu.exec(text);
  if(day && (/^[dtjg]$/i.test(day[1]) || qualifiers.day.includes(norm(day[1]))))
    return Number(day[2]);
}

// Only start/end distances are relative to a day. A bare distance is a rider radius.
function dayDistance(text) {
  if(!/\d/.test(text))return;
  for(const gap of text.matchAll(/\s+/gu)) {
    const left=text.slice(0,gap.index), right=text.slice(gap.index+gap[0].length);
    for(const [date,interval] of [[left,right],[right.replace(/^(?:of|du|del|von) /i,''),left]]) {
      const day=numericDay(date) ?? days.get(norm(date));
      if(!day)continue;
      const along=numeric(interval)?.where.along;
      if(along && (along.ref==='start' || along.ref==='end'))return {where:{day,along}};
    }
  }
}

// Only consume a complete modifier. In particular, keep house numbers and
// unrecognized constraints on the ordinary name/model path.
function numeric(text) {
  if(!/\d/.test(text))return;
  const day=numericDay(text);
  if(day)return {where:{day}};
  const interval=/^(?:(?:between|zwischen|entre|tra|fra)\s+)?km\s*(\d+(?:[.,]\d+)?)\s*(?:[-–]|and|und|et|e|to|bis)\s*(?:km\s*)?(\d+(?:[.,]\d+)?)$/i.exec(text);
  if(interval) {
    const [from,to]=interval.slice(1).map(n=>Number(n.replace(',','.')));
    if(from<to && to<=100000)return {where:{along:{ref:'km',from:{value:from,unit:'km'},to:{value:to,unit:'km'}}}};
    return;
  }
  const mark=/^(?:(after|nach|apres|après|dopo|before|vor|avant|prima di)\s+)?km\s*(\d+(?:[.,]\d+)?)$/i.exec(text);
  const distance=/^([^\d]+?\s+)?(\d+(?:[.,]\d+)?)\s*([\p{L}\p{M}]+)(?:\s+([^\d]+))?$/u.exec(text);
  if(!mark && !distance)return;
  let [,prefix,number,unit,suffix]=distance || [null,null,mark[2],'km'];
  // French puts the qualifier between the number and unit ("3 prochains km").
  if(suffix && qualifiers.kilometres.includes(norm(suffix.split(/\s+/)[0]))) {
    const [km,...tail]=suffix.split(/\s+/);
    suffix=[unit,...tail].join(' ');
    unit=km;
  }
  const metres=qualifiers.metres.includes(norm(unit));
  if(!metres && !qualifiers.kilometres.includes(norm(unit)))return;
  const value=Number(number.replace(',','.'))/(metres?1000:1);
  if(!(value>0 && value<=100000))return;
  const amount={value,unit:'km'};
  if(mark) {
    const side=!mark[1]?'at':/^(after|nach|apres|après|dopo)$/i.test(mark[1])?'from':'to';
    return {where:{along:{ref:'km',[side]:amount}}};
  }
  if([prefix,suffix].some(s=>s && !/^[\p{L}\p{M}'’\s]+$/u.test(s)))return;
  const left=norm(prefix||''), right=norm(suffix||'');
  const link=within.find(term=>left===term || left.startsWith(term+' '));
  const head=link && (right || left!==link) ? left.slice(link.length).trim() : left;
  if(!head && /^(?:off (?:the )?route|from the route|von der route|du parcours|dal percorso)$/.test(right))
    return {where:{scope:'route'},radius:amount};
  const anchor=/^(?:(max|maxi|or less) )?(?:from|von|de|d|da|dalla) (.+)$/.exec(right);
  if(anchor && rider.has(anchor[2]) && (!head || qualifiers.radius.includes(head) || head==='a' && anchor[1]))
    return {where:{scope:'here'},radius:amount};
  // Repeated cues must agree. "First 5 km before the finish" has two different edges.
  const tail=right.replace(routeTail,'');
  if(head && tail && !(qualifiers.last.includes(head) && beforeEnd.has(tail)))return;
  const key=head || tail;
  if(right===tail && (!key || here.has(key) || qualifiers.radius.includes(key)))
    return {where:{scope:'here'},radius:amount};
  if(qualifiers.first.includes(key))return {where:{along:{ref:'start',to:amount}}};
  if(qualifiers.last.includes(key) || beforeEnd.has(key))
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
      const filters=numeric(modifier) || (exact && (dayDistance(modifier) || section(modifier)));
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
