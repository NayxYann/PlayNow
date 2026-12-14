# Polices embarquées

| Fichier | Origine | Licence |
|---|---|---|
| `Inter-Regular.ttf`, `Inter-SemiBold.ttf` | [Inter](https://rsms.me/inter/) (paquet npm `@fontsource/inter`, sous-ensemble « latin »), converties de WOFF2 en TTF | SIL Open Font License 1.1 (`LICENSE-Inter.txt`) |
| `lucide-subset.ttf` | [Lucide](https://lucide.dev) (paquet npm `lucide-static`), réduite aux icônes utilisées | ISC (`LICENSE-Lucide.txt`) |

## Régénérer

```bash
npm pack @fontsource/inter lucide-static && for f in *.tgz; do mkdir -p "${f%.tgz}"; tar -xzf "$f" -C "${f%.tgz}"; done
pip install fonttools brotli
```

```python
from fontTools.ttLib import TTFont
from fontTools import subset
import json

# Inter : WOFF2 → TTF
for w, name in [(400, "Inter-Regular"), (600, "Inter-SemiBold")]:
    f = TTFont(f"fontsource-inter-*/package/files/inter-latin-{w}-normal.woff2")
    f.flavor = None
    f.save(f"{name}.ttf")

# Lucide : on ne garde que les icônes listées dans src/icons.rs (table GSUB retirée).
cp = json.load(open("lucide-static-*/package/font/codepoints.json"))
f = TTFont("lucide-static-*/package/font/lucide.ttf", lazy=True)
for t in ["GSUB", "GPOS", "GDEF"]:
    if t in f:
        del f[t]
opts = subset.Options(); opts.layout_features = []; opts.drop_tables += ["GSUB", "GPOS", "GDEF"]
s = subset.Subsetter(opts)
s.populate(unicodes=[cp[name] for name in ICONES])  # noms Lucide de src/icons.rs
s.subset(f)
f.save("lucide-subset.ttf")
```

Pour ajouter une icône : ajoute son nom Lucide à la liste, régénère `lucide-subset.ttf` et ajoute la constante dans `src/icons.rs` (le code est dans `codepoints.json`).
