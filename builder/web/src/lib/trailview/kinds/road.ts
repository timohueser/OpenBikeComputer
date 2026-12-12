// Roads: their street lamps and frontage models. The ground plan's mesh or the paint draws the road itself.
import { lampKind } from '../roads/lamps';
import { streets } from '../models/streets';

const models = Object.fromEntries(Object.entries(streets).map(([name, model]) => [name, model.spec]));
export default { ...lampKind, models: { ...lampKind.models, ...models } };
