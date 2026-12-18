"""Codex-authored, synthetic, unreviewed development prompts. Never use as an unseen sample."""

LANGS = ("en", "de", "fr", "it")


def cases():
    def task(key, family, request, target, texts, *, group=None, ignored=None):
        for i, (lang, text) in enumerate(zip(LANGS, texts, strict=True)):
            gold = request or {"type": "place", "name": text}
            if ignored:
                gold = {**gold, "ignored": [ignored[i]]}
            yield dict(id=f"{lang}-{key}", group=group or key, lang=lang, family=family,
                       text=text, request=gold, target=target)

    def places(kind, **fields):
        return {"type": "places", "what": [kind], **fields}

    def endpoint(part):
        return places("restaurant", where={"scope": "route", "part": part})

    yield from task("station", "locality", places("train_station", where={"near": [{"name": "München"}]}),
                    "station-split", ["train station in München", "Bahnhof München", "gare de München", "stazione a München"])
    yield from task("valley", "locality", places("bakery", where={"near": [{"name": "Val di Nèspola"}]}),
                    "valley", ["Where's a bakery in Val di Nèspola?", "Bäckerei bei Val di Nèspola",
                               "Une boulangerie du côté de Val di Nèspola", "A Val di Nèspola dove trovo un panificio?"])
    yield from task("script", "locality", places("bakery", where={"near": [{"name": "नई दिल्ली"}]}),
                    "bakeries", ["bakeries near नई दिल्ली", "Wo gibt’s in नई दिल्ली Bäckereien?",
                                 "boulangeries à नई दिल्ली", "cerco un forno vicino a नई दिल्ली"])
    yield from task("typo", "short", places("restaurant"), "start",
                    ["restaurnts", "Restauratns", "restauarnts", "ristornati"])
    yield from task("postcode", "address", None, "house",
                    ["12 Kaiser-Joseph-Straße, 79098 Freiburg", "Kaiser-Joseph-Str. 12, 79098 Freiburg",
                     "12, Kaiser Joseph Straße 79098 Freiburg", "Kaiser-Joseph-Straße 12 79098 Freiburg"])
    street = "Straße der Freundschaft zwischen Freiburg im Breisgau und seinen europäischen Partnerstädten"
    yield from task("long-house", "address", None, "long-house",
                    [f"17 {street}", f"{street} 17 Freiburg", f"17, {street}", f"{street} 17, Freiburg"])

    for part, texts in [
        ("start", ["food at a restaurant by the start", "Restaurant am Tourstart",
                   "un resto au départ", "ristorante alla partenza"]),
        ("end", ["food at a restaurant by the finish", "Restaurant am Tourende",
                 "un resto à l’arrivée", "ristorante all’arrivo"]),
    ]:
        for row in task(part, "endpoint", endpoint(part), part, texts, group="ends"):
            # "by the start" specifies proximity. The other starts default to the first section.
            if part == "start" and row["lang"] != "en":
                row["request"] = places("restaurant", where={"scope": "route", "part": part, "section": True})
            yield row
    yield from task("section", "section", places("restaurant", where={"scope": "route", "part": "end", "section": True}),
                    "end", ["restaurants on the last stretch", "Restaurants im letzten Abschnitt",
                            "des restaurants sur le dernier tronçon", "ristoranti nell’ultimo tratto"])
    yield from task("day", "day", places("restaurant", where={"day": 2, "part": "end"}), "end",
                    ["Where can I find a restaurant as day two ends?", "Restaurants zum Abschluss von Tag 2",
                     "Un resto à la fin de la deuxième étape", "Dove trovo un ristorante a fine tappa 2?"])
    yield from task("metres", "radius", places("bakery", radius={"value": .35, "unit": "km"},
                                             where={"scope": "here"}), "nearby",
                    ["a bakery within 350 m of me", "Bäcker höchstens 350 Meter von mir entfernt",
                     "boulangerie à moins de 350 m d’ici", "panifici nel raggio di 350 m da qui"])
    yield from task("decimal", "radius", places("bakery", radius={"value": 1.25, "unit": "km"},
                                              where={"scope": "here"}), "bakeries",
                    ["bakeries within 1.25 km of here", "Bäckereien bis 1,25 km von hier",
                     "à 1,25 km de moi maximum, une boulangerie", "qui intorno panifici entro 1,25 km"])
    yield from task("courtyard", "partial", places("restaurant"), "start",
                    ["restaurant with a courtyard", "Restaurant mit Innenhof",
                     "un resto avec cour intérieure", "ristorante con cortile"],
                    ignored=["with a courtyard", "mit Innenhof", "avec cour intérieure", "con cortile"])
    yield from task("split", "edit", {"type": "split", "days": 3}, None,
                    ["Make this a three-day ride", "Die Tour bitte auf 3 Tage verteilen",
                     "Découpe mon parcours en trois étapes", "Fammi tre tappe con questo percorso"])
    yield from task("negated", "unsupported", {"type": "none"}, None,
                    ["Don't reverse my ride", "Tour bloß nicht umdrehen",
                     "Ne retourne pas mon itinéraire", "Non invertire il giro"])
    yield from task("reroute", "unsupported", {"type": "none"}, None,
                    ["Redo the second day on asphalt only", "Tag zwei bitte neu planen, nur Asphalt",
                     "Recalcule la deuxième étape sans piste", "Rifai la tappa 2 solo su asfalto"])
    yield from task("long", "length", endpoint("end"), "end", [
        "Once we finish riding, which restaurants are close to the finish of the planned route?",
        "Wir möchten später essen gehen, welche Restaurants gibt es denn am Ziel unserer Tour?",
        "On aimerait dîner après le vélo, tu me trouves un restaurant à l’arrivée du parcours ?",
        "Dopo tutta questa pedalata vorremmo cenare, mi trovi un ristorante alla fine del giro?",
    ])
    yield from task("overflow", "length", endpoint("end"), "end",
                    [a + "." * (80-len(a+b)) + b for a, b in [
                        ("restaurant", " by end"), ("Restaurant", " am Ziel"),
                        ("resto", " à la fin"), ("ristoranti", " alla fine")]])
