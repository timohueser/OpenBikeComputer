export OUT=$PWD/../../work/built.jsonl; N="reuse(true);use();old(0)"
python3 ab.py 2.5 $1 "part 1|$N;old(1);use('eager')" "both built|$N" --rounds $2 --lap 40 >/dev/null
