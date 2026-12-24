/** The records of the library database, and the checks that a record read from a file or the database has their fields. */

export const bikes = ['road', 'gravel', 'touring', 'mtb', 'hiking'] as const;
export type Bike = typeof bikes[number];

/** The simplified line and the numbers of a route or a ride, so that a list or a map needs no other data. */
export interface Summary {
    /** Longitude, latitude, longitude, latitude, …, rounded to 5 decimals: the simplified line of `summarize`. */
    line: number[];
    /** The height in metres of each point of `line`, or null where it is not known. */
    heights: (number | null)[];
    /** West, south, east, north of the whole line, before it was simplified. */
    bounds: [number, number, number, number];
    lengthM: number;
    climbM: number;
    /** The highest point of the whole line, or null when no height is known. */
    highestM: number | null;
    seconds: number;
    bike: Bike;
}

/** `seconds` is the riding time that the routing gives. */
export interface RouteSummary extends Summary {
    days: number;
}

/** `seconds` is the whole time from the first point to the last. */
export interface RideSummary extends Summary {
    /** Unix seconds of the first point. */
    start: number;
    movingS: number;
}

export interface RouteRecord {
    id: string;
    name: string;
    updatedAt: number;
    /** Null only while the plan never had a calculated line. */
    summary: RouteSummary | null;
    /** The planner checks a plan when it opens it. */
    trip: unknown;
}

/** The display name includes the fallback title. The device key uses the original stored name. */
export interface RouteListing extends Omit<RouteRecord, 'trip'> {
    plan: boolean;
    sentKey: string;
}

export type CoverItem = Omit<RouteRecord, 'trip'> | RideRecord;

/** The open state of a route that the rider did not save, by the id of the route. A route that is not stored has only
 * its draft. */
export interface DraftRecord {
    id: string;
    updatedAt: number;
    /** The planner checks a trip when it opens it. */
    trip: unknown;
}

export interface RideRecord {
    /** The UTC time of the first point, `YYYYMMDDTHHMMSSZ`. Two files with the same key are the same ride. */
    key: string;
    name: string;
    source: 'device' | 'file';
    format: 'obcride' | 'fit' | 'gpx';
    summary: RideSummary;
    maxHr: number | null;
    ftp: number | null;
    /** The trip of the device that the ride belongs to. */
    trip?: RideTrip;
    /** `storeId:objectId` of the ride on the device: a card gets a new `StoreId` when it is initialized, and it never
     * gives an `ObjectId` again. */
    device?: string;
    /** The id of the photo that the rider chose for the cards of the ride. With no such photo, the cards show the cover. */
    photo?: string;
    /** Only for a ride on the trainer: the key of its route (`routeKey`), and where on it the ride began and ended, in metres. */
    indoor?: { route: string; from: number; to: number };
}

/** `key` is the trip key of the device in decimal; `day` counts from 1. */
export interface RideTrip {
    key: string;
    day: number;
    name: string;
}

/**
 * The place of each point of the summary line in a cover image, 9 bytes for each point (`pack` of `lib/covers/line.ts`).
 * `x` and `y` are pixels of the image; a point beside the eye can be millions of pixels outside it. In `eye`, the low
 * 7 bits code the distance from the eye, 0 where the point has no place (behind the eye, or terrain with no data), and
 * the high bit is set where the point is visible.
 */
export interface CoverPoints { x: Float32Array; y: Float32Array; eye: Uint8Array }

/**
 * The cover of a route or a ride. `state` and `tries` belong to `lineKey`, the `coverKey` of the route or the ride when
 * the cover job last worked on it. `waiting`: the job renders it again; `none`: no cover is possible for this line, as no
 * view holds it or TrailView has no data there; `failed`: three tries failed. With `waiting` and `failed`, `image` and
 * `points` can be the cover of an earlier line.
 */
export interface CoverRecord {
    /** The id of the route or the key of the ride. */
    id: string;
    lineKey: string;
    state: 'waiting' | 'done' | 'failed' | 'none';
    image?: Blob;
    points?: CoverPoints;
    /** The credits of the data in `image`, as `still` gives them. A cover made before they were kept has none. */
    credits?: string[];
    tries: number;
    /** The picture of the map for a card whose record gets no cover. */
    map?: MapPicture;
}

/**
 * A still picture of the planner map around the summary line, with no labels, in each theme. `tries` belongs to
 * `lineKey`, as in a cover; `none`: the line is outside the map data. Both images share `points` and `credits`.
 */
export interface MapPicture {
    lineKey: string;
    tries: number;
    none?: true;
    points?: CoverPoints;
    credits?: string[];
    light?: Blob;
    dark?: Blob;
}

/** A photo of a ride. Its place on the line comes from `time` against the times of the ride, or from `place` where the
 * time gives none (`lib/ride/photos.ts`). */
export interface PhotoRecord {
    /** The key of its ride, then a hash of the file of the photo: the same file is the same photo of a ride. */
    id: string;
    /** The key of its ride. */
    ride: string;
    /** Unix seconds when the rider took the photo, or null when the file has no time. */
    time: number | null;
    /** Longitude and latitude in degrees, only for a photo that has its place from the GPS place of the file. */
    place?: [number, number];
    /** The copy: a JPEG with a longest side of 2048 pixels at most. */
    image: Blob;
    /** A JPEG with a longest side of 160 pixels, for a mark and a list. */
    small: Blob;
}

/** A photo record with no image, as a backup file holds it. */
export type PhotoEntry = Omit<PhotoRecord, 'image' | 'small'>;

export interface DeletedRide {
    key: string;
    device?: string;
}

/** The objects of a route on the card `card` (a store id), as decimal object ids. `days` holds the route of each riding day
 * as last put, an empty string before its first put; a route that is gone from the card keeps its id, and `gone` lists the
 * ids that the last listing of the card did not hold. `crcs` holds the CRC-32 of the file of each day as last put or found
 * on the card. `trips` and `tripKeys` hold the trip object and its trip key in decimal of each part of a plan of several
 * days, an empty string for none. `key` is the `sentKey` of the route when its last send finished, else empty. */
export interface SentRoute {
    key: string;
    card: string;
    days: string[];
    crcs: number[];
    gone: string[];
    trips: string[];
    tripKeys: string[];
}

/** The route is on the device: its entry names the card `card`, and its last send finished. The day routes that the rider
 * deleted on the device since then do not change it. */
export const allOnCard = (copy: SentRoute | undefined, card: string | undefined): boolean =>
    !!copy && copy.card === card && copy.key !== '';

/** A box of a map area, in whole microdegrees. */
export interface MapBox { minLat: number; minLon: number; maxLat: number; maxLon: number }

/** The area and the colours of the map that the rider chose for the device and that is not sent yet. */
export interface NextMap {
    /** Ids of regions of the map catalog. */
    regions: string[];
    boxes: MapBox[];
    /** The ids of the map styles for the day and for the night. */
    light: string;
    dark: string;
    /** The versions of the two map styles, where known. An edit of a style of the rider keeps its id and raises its version. */
    lightVersion?: number;
    darkVersion?: number;
    /** The size of the download of the whole map. */
    bytes: number;
}

/** The values of the `state` store. */
export interface LibraryState {
    /** The route that the planner opens. */
    active: string | null;
    /** Routes that wait to go to the device. */
    waiting: string[];
    /** Routes to remove from the device. */
    leaving: string[];
    /** The routes sent to a device, by route id. */
    sent: Record<string, SentRoute>;
    /** Rides that the rider deleted; no import adds them again. */
    deleted: DeletedRide[];
    /** Rides that the rider took out of their group; no ride joins them. */
    apart: string[];
    nextMap: NextMap | null;
}

export const rideKey = /^\d{8}T\d{6}Z$/;

const isNumber = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value);
const isString = (value: unknown): value is string => typeof value === 'string';
const optional = (value: unknown, check: (value: unknown) => boolean) => value === undefined || check(value);
export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const isStrings = (value: unknown): value is string[] => Array.isArray(value) && value.every(isString);

function isSummary(value: unknown): value is Summary {
    if (!isRecord(value)) return false;
    const { line, heights, bounds } = value;
    return Array.isArray(line) && line.length % 2 === 0 && line.every(isNumber)
        && Array.isArray(heights) && heights.length * 2 === line.length && heights.every(h => h === null || isNumber(h))
        && Array.isArray(bounds) && bounds.length === 4 && bounds.every(isNumber)
        && [value.lengthM, value.climbM, value.seconds].every(isNumber) && (value.highestM === null || isNumber(value.highestM))
        && bikes.includes(value.bike as Bike);
}

export const isRouteSummary = (value: unknown): value is RouteSummary =>
    isSummary(value) && Number.isInteger((value as RouteSummary).days) && (value as RouteSummary).days >= 1;

export const isRideSummary = (value: unknown): value is RideSummary =>
    isSummary(value) && isNumber((value as RideSummary).start) && isNumber((value as RideSummary).movingS);

export function isRouteRecord(value: unknown): value is RouteRecord {
    return isRecord(value) && isString(value.id) && !!value.id && isString(value.name) && isNumber(value.updatedAt)
        && (value.summary === null || isRouteSummary(value.summary)) && value.trip !== undefined;
}

export const isDraftRecord = (value: unknown): value is DraftRecord =>
    isRecord(value) && isString(value.id) && !!value.id && isNumber(value.updatedAt) && value.trip !== undefined;

export function isRideRecord(value: unknown): value is RideRecord {
    return isRecord(value) && isString(value.key) && rideKey.test(value.key) && isString(value.name)
        && ['device', 'file'].includes(value.source as string) && ['obcride', 'fit', 'gpx'].includes(value.format as string)
        && isRideSummary(value.summary) && (value.maxHr === null || isNumber(value.maxHr)) && (value.ftp === null || isNumber(value.ftp))
        && optional(value.trip, isTrip) && optional(value.device, isString) && optional(value.photo, isString)
        && optional(value.indoor, indoor => isRecord(indoor) && isString(indoor.route) && isNumber(indoor.from) && isNumber(indoor.to));
}

export const isPhotoEntry = (value: unknown): value is PhotoEntry => isRecord(value) && isString(value.id) && /^[\w-]+$/.test(value.id)
    && isString(value.ride) && rideKey.test(value.ride) && (value.time === null || isNumber(value.time))
    && optional(value.place, place => Array.isArray(place) && place.length === 2 && place.every(isNumber)) && (value.time === null) === (value.place !== undefined);

const isTrip = (value: unknown): value is RideTrip => isRecord(value) && isString(value.key) && /^[1-9]\d*$/.test(value.key)
    && Number.isInteger(value.day) && (value.day as number) >= 1 && isString(value.name);

const isSent = (value: unknown): value is Record<string, SentRoute> => isRecord(value)
    && Object.values(value).every(route => isRecord(route) && isString(route.key) && isString(route.card) && isStrings(route.days)
        && Array.isArray(route.crcs) && route.crcs.length === route.days.length && route.crcs.every(Number.isInteger)
        && isStrings(route.gone) && isStrings(route.trips) && isStrings(route.tripKeys));

const isDeleted = (value: unknown): value is DeletedRide =>
    isRecord(value) && isString(value.key) && rideKey.test(value.key) && optional(value.device, isString);

const isBox = (value: unknown): value is MapBox =>
    isRecord(value) && [value.minLat, value.minLon, value.maxLat, value.maxLon].every(Number.isInteger)
    && (value.minLat as number) < (value.maxLat as number) && (value.minLon as number) < (value.maxLon as number);

const isNextMap = (value: unknown): value is NextMap => isRecord(value) && isStrings(value.regions)
    && Array.isArray(value.boxes) && value.boxes.every(isBox) && isString(value.light) && isString(value.dark) && isNumber(value.bytes)
    && optional(value.lightVersion, isNumber) && optional(value.darkVersion, isNumber);

/** The check of each value of the `state` store. */
export const stateChecks: { [K in keyof LibraryState]: (value: unknown) => value is LibraryState[K] } = {
    active: (value): value is string | null => value === null || isString(value),
    waiting: isStrings,
    leaving: isStrings,
    sent: isSent,
    deleted: (value): value is DeletedRide[] => Array.isArray(value) && value.every(isDeleted),
    apart: isStrings,
    nextMap: (value): value is NextMap | null => value === null || isNextMap(value),
};
