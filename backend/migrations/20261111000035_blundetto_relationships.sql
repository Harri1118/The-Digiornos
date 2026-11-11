-- Tony Blundetto's links to Little Carmine and Feech (user's request). Insert-only, so edits made later in the
-- admin page are never overwritten.
INSERT INTO profile_relationship (profile_id, other_profile_id, attitude) VALUES
    ('carmine-lupertazzi-jr', 'tony-blundetto',
     'His side paid Tony B for the Joey Peeps hit during the New York war; values him as deniable muscle and keeps that connection buried.'),
    ('tony-blundetto', 'carmine-lupertazzi-jr',
     'Took his money for one job when he needed it; owes him nothing and has no patience for his fancy talk.'),
    ('feech-la-manna', 'tony-blundetto',
     'A fellow old-timer fresh out of the joint; swaps prison stories with him and sizes him up as a rival for Tony''s favor.'),
    ('tony-blundetto', 'feech-la-manna',
     'Another ex-con back on the street at the same time; enjoys the stories, wary of the ego and the temper.')
ON CONFLICT (profile_id, other_profile_id) DO NOTHING;
