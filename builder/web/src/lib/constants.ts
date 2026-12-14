/**
 * Links out of the app, in one place.
 *
 * The docs and the landing page (with the live demo on it) are the other two
 * surfaces of the same site, and where they are depends on how *this* bundle was
 * deployed. `VITE_SITE_BASE` is that fact:
 *
 *   * unset — the default — means the site is somewhere else, so name it
 *     absolutely. That is the dev server: it is not served from the site, and a
 *     relative link there would point at nothing.
 *   * set to a relative prefix (the deploy passes `../`, because the app is
 *     published at `/plan/` beside `/docs/`) means the site is right here.
 *     Nothing absolute is baked in, so the whole artifact survives the move to a
 *     custom domain — see .github/workflows/deploy-site.yml.
 */
const SITE_BASE: string =
    import.meta.env.VITE_SITE_BASE || "https://openbikecomputer.com/";

export const LINKS = {
    /** The English translation of the Datenschutzerklärung. */
    privacy: `${SITE_BASE}docs/privacy/`,
    /**
     * The bundle's own third-party notices, emitted beside it at build time by
     * `vite/third-party-licenses.ts` — so it stays relative in every tier.
     * `vite dev` has no bundle and therefore no file; the link 404s there by design,
     * because a stale checked-in copy would be worse than an absent one.
     */
    licenses: "./third-party-licenses.txt",
};
