# Web assets

Requires Node.js 22 or later. From the repository root:

```sh
npm ci --prefix companion-ios/WebAssets
npm test --prefix companion-ios/WebAssets
```

The install runs `prepare.mjs`, which writes the map styles, the layer pictures, the search bar
(`search.ts`), the Explore page (`explore.ts`), the colours, the icons and the typefaces of the web
planner into the resources of `OBCUI`. XcodeGen runs it before
it generates the app project. Generated files stay out of git. Run the install before standalone
OBCKit package tests.
