const at = [[8.3900, 46.8172], [8.3925, 46.8180], [8.3950, 46.8178], [8.3975, 46.8188], [8.4010, 46.8196], [8.4040, 46.8215]];
trailView.showRoutes([{ line: at, colours: at.slice(1).map(() => '#d9480f') }]);
trailView.showPins([{ coordinate: at[0], colour: '#1971c2' }, { coordinate: at[2], colour: '#2f9e44' }, { coordinate: at[4], colour: '#c2255c' }, { coordinate: at[5], colour: '#5f3dc4' }]);
await trailView.waitForIdle(); return JSON.stringify({ working: trailView.pacer.rate });
