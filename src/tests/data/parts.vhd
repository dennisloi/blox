library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity parts is
  port (
    clk_i : in    std_logic;
    rst_i : in    std_logic;
    in_i  : in    std_logic_vector(15 downto 0);
    out_o : out   std_logic_vector(15 downto 0);
    any_o : out   std_logic
  );
end entity parts;

architecture rtl of parts is
  constant LANES : natural := 2;
  constant W     : natural := 8;
  type kind_t is (SMALL, BIG);
  attribute keep : boolean;
  signal sum_s   : unsigned(15 downto 0);
  signal lasts_s : std_logic_vector(LANES - 1 downto 0);
  signal kind_s  : kind_t := SMALL;
  signal next_v  : unsigned(W - 1 downto 0) := x"01";
  signal hits_s  : unsigned(7 downto 0) := (others => '0');
  attribute keep of hits_s : signal is true;

  function any(x : std_logic_vector) return std_logic is
    variable r : std_logic := '0';
  begin
    for i in x'range loop
      r := r or x(i);
    end loop;
    return r;
  end function any;
begin
  lane_gen : for i in 0 to LANES - 1 generate
    signal local_s : unsigned(W - 1 downto 0);
  begin
    u_lane : entity work.lane
      generic map (WIDTH => W, STEP => i + 1)
      port map (
        clk_i  => clk_i,
        on_i   => not rst_i,
        data_i => in_i(i * W + W - 1 downto i * W),
        more_i => next_v,
        sum_o  => local_s,
        last_o => lasts_s(i),
        spare_o => open
      );
    sum_s(i * W + W - 1 downto i * W) <= local_s;
  end generate lane_gen;

  count : process (clk_i) is
  begin
    if rising_edge(clk_i) then
      if any(lasts_s) = '1' or sum_s(3 downto 0) = 5 then
        hits_s <= hits_s + 1;
        kind_s <= BIG;
      elsif kind_s = BIG then
        next_v <= next_v + LANES;
        kind_s <= SMALL;
      end if;
    end if;
  end process count;

  out_o <= std_logic_vector(sum_s xor resize(hits_s, 16));
  any_o <= any(lasts_s);
end architecture rtl;
