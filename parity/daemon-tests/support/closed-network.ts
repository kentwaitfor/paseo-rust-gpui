/** Nothing listens there. */
const NOBODY = "http://127.0.0.1:9";

/** Variables for every program that a test starts. The real program of a provider then reaches this machine only. */
export const CLOSED_NETWORK = {
  http_proxy: NOBODY,
  https_proxy: NOBODY,
  all_proxy: NOBODY,
  no_proxy: "127.0.0.1,localhost,::1",
  HTTP_PROXY: NOBODY,
  HTTPS_PROXY: NOBODY,
  ALL_PROXY: NOBODY,
  NO_PROXY: "127.0.0.1,localhost,::1",
};
