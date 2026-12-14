import {test} from 'node:test';
import assert from 'node:assert/strict';
import {routeResults} from '../web/route-results.mjs';

test('coverage favours proximity when route positions are close', () => {
  const rows = [
    {source:'far',position:{along:50,distance:.9}},
    {source:'near',position:{along:50.1,distance:.01}},
  ];
  assert.equal(routeResults(rows,[0,100],1)[0].source,'near');
});
