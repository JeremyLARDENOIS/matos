UPDATE provider_routing SET strategy = 'priority' WHERE strategy IN ('most_remaining', 'sticky');

ALTER TABLE provider_routing
    DROP CONSTRAINT provider_routing_strategy_check,
    ADD CONSTRAINT provider_routing_strategy_check
        CHECK (strategy IN ('priority', 'round_robin'));
