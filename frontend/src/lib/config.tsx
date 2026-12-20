import {
  createContext,
  type ReactNode,
  useContext,
  useEffect,
  useState,
} from "react";

import {
  type AppConfig,
  DEFAULT_EXPIRY_OPTIONS,
  fetchAppConfig,
} from "@/lib/api";

/**
 * Used when /api/config cannot be reached (offline, static preview, backend
 * still starting). Captcha is disabled and the backend's built-in expiry list
 * is assumed.
 */
export const FALLBACK_CONFIG: AppConfig = {
  ok: true,
  version: "4.0.0",
  captcha: {
    enabled: false,
    endpoint: "/captcha/",
  },
  limits: {
    maxBodyLength: 500_000,
  },
  expiryOptions: DEFAULT_EXPIRY_OPTIONS,
};

interface AppConfigState {
  config: AppConfig | null;
}

const AppConfigContext = createContext<AppConfigState>({ config: null });

export function AppConfigProvider({ children }: { children: ReactNode }) {
  const [config, setConfig] = useState<AppConfig | null>(null);

  useEffect(() => {
    let cancelled = false;

    fetchAppConfig()
      .then((loaded) => {
        if (!cancelled) {
          setConfig(loaded);
        }
      })
      .catch((error) => {
        console.error(
          "[config] Failed to load /api/config, using fallback.",
          error,
        );
        if (!cancelled) {
          setConfig(FALLBACK_CONFIG);
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <AppConfigContext.Provider value={{ config }}>
      {children}
    </AppConfigContext.Provider>
  );
}

export function useAppConfigState(): AppConfigState {
  return useContext(AppConfigContext);
}

/** Throws while config is still loading; only use below the config gate. */
export function useAppConfig(): AppConfig {
  const { config } = useContext(AppConfigContext);

  if (!config) {
    throw new Error("AppConfig is not loaded yet.");
  }

  return config;
}
