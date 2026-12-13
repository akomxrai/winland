// Общий код погоды для бара и всплывающего окна: Open-Meteo (без ключа), описания, иконки.

export interface City {
  name: string;
  admin?: string | null;
  country?: string | null;
  lat: number;
  lon: number;
}
export interface WeatherState {
  city: City;
  recent: City[];
}

export type Kind = "clear" | "partly" | "cloudy" | "fog" | "rain" | "snow" | "storm";

export interface Weather {
  current: { temp: number; feels: number; code: number; isDay: boolean; wind: number; humidity: number; time: string };
  hourly: { time: string; temp: number; code: number; isDay: boolean; pop: number }[];
  daily: { date: string; code: number; min: number; max: number; pop: number }[];
  sunrise: string;
  sunset: string;
}

interface ForecastResponse {
  current: {
    time: string;
    temperature_2m: number;
    apparent_temperature: number;
    weather_code: number;
    is_day: number;
    wind_speed_10m: number;
    relative_humidity_2m: number;
  };
  hourly: { time: string[]; temperature_2m: number[]; weather_code: number[]; is_day: number[]; precipitation_probability: number[] };
  daily: {
    time: string[];
    weather_code: number[];
    temperature_2m_max: number[];
    temperature_2m_min: number[];
    precipitation_probability_max: number[];
    sunrise: string[];
    sunset: string[];
  };
}

export async function fetchWeather(city: City): Promise<Weather> {
  const q = new URLSearchParams({
    latitude: String(city.lat),
    longitude: String(city.lon),
    current: "temperature_2m,apparent_temperature,weather_code,is_day,wind_speed_10m,relative_humidity_2m",
    hourly: "temperature_2m,weather_code,is_day,precipitation_probability",
    daily: "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset",
    wind_speed_unit: "ms",
    timezone: "auto",
    forecast_days: "7",
  });
  const res = await fetch(`https://api.open-meteo.com/v1/forecast?${q}`);
  if (!res.ok) throw new Error(`Open-Meteo: HTTP ${res.status}`);
  const j = (await res.json()) as ForecastResponse;

  // Почасовой прогноз — с текущего часа, 24 значения.
  const hour = j.current.time.slice(0, 13);
  let start = j.hourly.time.findIndex((t) => t.slice(0, 13) >= hour);
  if (start < 0) start = 0;
  const hourly = j.hourly.time.slice(start, start + 24).map((time, k) => ({
    time,
    temp: j.hourly.temperature_2m[start + k],
    code: j.hourly.weather_code[start + k],
    isDay: j.hourly.is_day[start + k] === 1,
    pop: j.hourly.precipitation_probability[start + k] ?? 0,
  }));

  return {
    current: {
      temp: j.current.temperature_2m,
      feels: j.current.apparent_temperature,
      code: j.current.weather_code,
      isDay: j.current.is_day === 1,
      wind: j.current.wind_speed_10m,
      humidity: j.current.relative_humidity_2m,
      time: j.current.time,
    },
    hourly,
    daily: j.daily.time.map((date, i) => ({
      date,
      code: j.daily.weather_code[i],
      min: j.daily.temperature_2m_min[i],
      max: j.daily.temperature_2m_max[i],
      pop: j.daily.precipitation_probability_max[i] ?? 0,
    })),
    sunrise: j.daily.sunrise[0],
    sunset: j.daily.sunset[0],
  };
}

interface GeoResponse {
  results?: { name: string; admin1?: string; country?: string; latitude: number; longitude: number }[];
}

export async function searchCities(query: string): Promise<City[]> {
  const q = new URLSearchParams({ name: query, count: "6", language: "ru", format: "json" });
  const res = await fetch(`https://geocoding-api.open-meteo.com/v1/search?${q}`);
  if (!res.ok) throw new Error(`Geocoding: HTTP ${res.status}`);
  const j = (await res.json()) as GeoResponse;
  return (j.results ?? []).map((r) => ({ name: r.name, admin: r.admin1 ?? null, country: r.country ?? null, lat: r.latitude, lon: r.longitude }));
}

export function describe(code: number, isDay: boolean): { kind: Kind; label: string } {
  if (code === 0) return { kind: "clear", label: isDay ? "Ясно" : "Ясная ночь" };
  if (code === 1) return { kind: "clear", label: "Преимущественно ясно" };
  if (code === 2) return { kind: "partly", label: "Переменная облачность" };
  if (code === 3) return { kind: "cloudy", label: "Пасмурно" };
  if (code === 45 || code === 48) return { kind: "fog", label: "Туман" };
  if (code >= 51 && code <= 55) return { kind: "rain", label: "Морось" };
  if (code === 56 || code === 57) return { kind: "rain", label: "Ледяная морось" };
  if (code === 61) return { kind: "rain", label: "Небольшой дождь" };
  if (code === 63) return { kind: "rain", label: "Дождь" };
  if (code === 65) return { kind: "rain", label: "Сильный дождь" };
  if (code === 66 || code === 67) return { kind: "rain", label: "Ледяной дождь" };
  if (code === 71) return { kind: "snow", label: "Небольшой снег" };
  if (code === 73) return { kind: "snow", label: "Снег" };
  if (code === 75) return { kind: "snow", label: "Сильный снегопад" };
  if (code === 77) return { kind: "snow", label: "Снежные зёрна" };
  if (code >= 80 && code <= 82) return { kind: "rain", label: "Ливень" };
  if (code === 85 || code === 86) return { kind: "snow", label: "Снегопад" };
  if (code === 95) return { kind: "storm", label: "Гроза" };
  if (code >= 96) return { kind: "storm", label: "Гроза с градом" };
  return { kind: "cloudy", label: "Облачно" };
}

export function formatTemp(t: number): string {
  const r = Math.round(t);
  return `${r > 0 ? "+" : r < 0 ? "−" : ""}${Math.abs(r)}°`;
}

// ---------- иконки (viewBox 64×64; анимация включается классом .anim в weather.css) ----------
const CLOUD = (fill: string, tr = "") =>
  `<g class="cloud" fill="${fill}" transform="${tr}"><rect x="16" y="36" width="34" height="10" rx="5"/><circle cx="25" cy="35" r="8"/><circle cx="36" cy="29" r="11"/><circle cx="45" cy="37" r="8"/></g>`;

const SUN = (tr = "") =>
  `<g transform="${tr}"><g class="rays" stroke="#ffc83d" stroke-width="3" stroke-linecap="round">${[0, 45, 90, 135, 180, 225, 270, 315]
    .map((a) => `<line x1="32" y1="11" x2="32" y2="16" transform="rotate(${a} 32 32)"/>`)
    .join("")}</g><circle cx="32" cy="32" r="10" fill="#ffc83d"/></g>`;

const MOON = (tr = "") =>
  `<g class="moon" transform="${tr}"><mask id="wm"><rect width="64" height="64" fill="#fff"/><circle cx="40" cy="26" r="12" fill="#000"/></mask><circle cx="30" cy="32" r="15" fill="#dfe6ff" mask="url(#wm)"/></g>`;

export function iconSvg(kind: Kind, isDay: boolean, size = 20, animated = false): string {
  let body = "";
  switch (kind) {
    case "clear":
      body = isDay ? SUN() : MOON();
      break;
    case "partly":
      body = (isDay ? SUN("translate(-2 -6) scale(.7)") : MOON("translate(-2 -6) scale(.7)")) + CLOUD("#eef2f8", "translate(6 4)");
      break;
    case "cloudy":
      body = CLOUD("#aab4c6", "translate(10 -6)") + CLOUD("#eef2f8", "translate(-2 4)");
      break;
    case "fog":
      body =
        CLOUD("#c9d0da", "translate(0 -8)") +
        `<g class="fogl" stroke="#c9d0da" stroke-width="3" stroke-linecap="round"><path d="M16 44h30"/><path d="M22 51h26"/><path d="M16 58h22"/></g>`;
      break;
    case "rain":
      body =
        CLOUD("#b7c2d6", "translate(0 -8)") +
        `<g stroke="#5eb3ff" stroke-width="3" stroke-linecap="round"><path class="d1" d="M24 45v6"/><path class="d2" d="M33 47v6"/><path class="d3" d="M42 45v6"/></g>`;
      break;
    case "snow":
      body =
        CLOUD("#c9d3e3", "translate(0 -8)") +
        `<g fill="#fff"><circle class="d1" cx="24" cy="48" r="2.2"/><circle class="d2" cx="33" cy="52" r="2.2"/><circle class="d3" cx="42" cy="48" r="2.2"/></g>`;
      break;
    case "storm":
      body =
        CLOUD("#8c97ad", "translate(0 -8)") +
        `<polygon class="bolt" points="36,36 27,49 33,49 29,60 43,44 36,44 40,36" fill="#ffd84d"/>`;
      break;
  }
  return `<svg class="wi${animated ? " anim" : ""}" viewBox="0 0 64 64" width="${size}" height="${size}" aria-hidden="true">${body}</svg>`;
}
