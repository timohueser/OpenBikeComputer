export OUT=$PWD/../../work/final-$1.jsonl; R="reuse(true);use();order(0);seldom(0);variant({})"
python3 ab.py 2.6 $1 "now|$R" "houses 1st|$R;order(1)" "lazy road|$R;use('lazy')" "both|$R;order(1);use('lazy')" "plants half as often|$R;seldom(1)" "scale 0.6|$R;variant({scale:0.6})" "before part 1|$R;reuse(false)" --rounds 2 --lap 40 > /dev/null; python3 table.py $OUT | cut -c1-62
