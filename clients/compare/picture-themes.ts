/**
 * The themes to take pictures in, by the original's names for them. The examples of the port that draw the same read
 * them from there too: `PICTURE_THEMES=zinc,pureBlack`.
 */
export const THEMES = (process.env.PICTURE_THEMES ?? "light,dark").split(",");
