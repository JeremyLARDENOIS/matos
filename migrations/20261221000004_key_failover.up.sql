ALTER TABLE provider_routing
    DROP CONSTRAINT provider_routing_strategy_check,
    ADD CONSTRAINT provider_routing_strategy_check
        CHECK (strategy IN ('priority', 'round_robin', 'most_remaining', 'sticky'));
