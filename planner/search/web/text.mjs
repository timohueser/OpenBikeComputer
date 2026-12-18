import addressTerms from './address-terms.json' with {type:'json'};

export function exact(s) {
  return String(s).toLowerCase().normalize('NFC').replace(/[^\p{L}\p{N}\p{M}]+/gu,' ').trim();
}

const latin = {'ß':'ss','ø':'o','ł':'l','æ':'ae','đ':'d','œ':'oe'};
export function norm(s) {
  return exact(s).replace(/[ßøłæđœ]/g,c=>latin[c]).normalize('NFD')
    .replace(/([a-z])[\u0300-\u036f]+/g,'$1').normalize('NFC');
}
export const germanAlternative=s=>s.replace(/ae/g,'a').replace(/oe/g,'o').replace(/ue/g,'u');
export const compact=s=>norm(s).replaceAll(' ','');
// All indexed characters sort below this scalar in SQLite's UTF-8 BINARY order.
export const prefixEnd=key=>key+'\u{10ffff}';

// The places view expands NULL to the sole name. An empty list means display text only.
export function searchNames({name,aliases}) {
  if (aliases==='') return [];
  return !aliases || aliases===name ? [name] : [name,...aliases.split(';')];
}

function dictionary(rows) {
  const entries=new Map();
  for(const row of rows)for(const word of row) {
    const key=norm(word),canonical=norm(row[0]);
    if(entries.has(key)&&entries.get(key)!==canonical)entries.set(key,null);
    else entries.set(key,canonical);
  }
  return entries;
}
const words=dictionary(addressTerms.words);
const suffixes=[...dictionary(addressTerms.suffixes)].filter(([k,v])=>k.length>=2&&v)
  .sort((a,b)=>b[0].length-a[0].length);

// Apply address language knowledge only when comparing or indexing street names.
export const streetNorm=s=>streetTerms(norm(s));
function streetTerms(text) {
  return text.split(' ').map(word=>{
    if(words.get(word))return words.get(word);
    for(const [suffix,full]of suffixes)
      if(word.endsWith(suffix)&&[...word].length>[...suffix].length+1)return word.slice(0,-suffix.length)+' '+full;
    return word;
  }).join(' ');
}

export function spelling(name,kind) {
  const key=exact(name);
  return (kind==='street'?streetTerms(key.replaceAll('ß','ss')):key).replaceAll(' ','');
}

export function hasSpelling(p,q) {
  const typed=spelling(q,p.kind);
  return searchNames(p).some(n=>spelling(n,p.kind)===typed);
}

export function editDistance(a,b) {
  a=[...a]; b=[...b];
  let row=Array.from({length:b.length+1},(_,i)=>i),previous;
  for(let i=0;i<a.length;i++) {
    const next=[i+1];
    for(let j=0;j<b.length;j++) {
      let value=Math.min(next[j]+1,row[j+1]+1,row[j]+(a[i]!==b[j]));
      if(i>0&&j>0&&a[i]===b[j-1]&&a[i-1]===b[j])value=Math.min(value,previous[j-1]+1);
      next.push(value);
    }
    previous=row;row=next;
  }
  return row[b.length];
}

export const editBudget=length=>length<5?0:length<9?1:2;
export function spans(q) {
  const tokens=norm(q).split(' ').slice(0,8),out=[];
  for(let a=0;a<tokens.length;a++)for(let b=a+1;b<=tokens.length;b++) {
    const term=tokens.slice(a,b).join('');
    out.push({term,length:[...term].length,replace:t=>[...tokens.slice(0,a),t,...tokens.slice(b)].join(' ')});
  }
  return out;
}
