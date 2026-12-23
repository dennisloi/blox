library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

-- Frame generator for a serial link
-- TODO: make the frame length a generic
entity frame_gen is
  generic (
    WIDTH : natural := 8;      -- data width
    DEPTH : positive := 16
  );
  port (
    clk_i             : in    std_logic;                     -- System clock
    rstn_i            : in    std_logic;                     -- Active low synchronous reset
    en_i, start_i     : in    std_logic;
    data_o            : out   std_logic_vector(WIDTH - 1 downto 0);
    marker_o          : out   std_logic                      -- Frame marker
  );
end entity frame_gen;

architecture rtl of frame_gen is
  type state_t is (IDLE, RUN, DONE);
  signal state   : state_t;
  signal cnt     : unsigned(7 downto 0);   -- frame counter
  constant C_MAX : natural := 200;

  component fifo is
    port (
      d : in std_logic
    );
  end component;

  function parity(v : std_logic_vector) return std_logic is
    variable p : std_logic := '0';
  begin
    for i in v'range loop
      p := p xor v(i);
    end loop;
    return p;
  end function;
begin

  ----------------------------------------
  -- FRAME COUNTER AND MARKER GENERATOR --
  ----------------------------------------
  p_count : process (clk_i)
  begin
    if rising_edge(clk_i) then
      if (rstn_i = '0') then
        cnt <= (others => '0');
      else
        cnt <= cnt + 1;  -- wraps
      end if;
    end if;
  end process p_count;

  p_fsm: process (clk_i) is
    variable v_n : integer;
  begin
    if rising_edge(clk_i) then
      case state is
        when IDLE =>
          if start_i = '1' then
            state <= RUN;
          end if;
        when RUN =>
          v_n := v_n + 1;
          if cnt = C_MAX then
            state <= DONE;
          elsif en_i = '0' then
            null;
          end if;
        when others =>
          state <= IDLE;
      end case;
    end if;
  end process;

  -------------------
  -- OUTPUTS --
  -------------------
  marker_o <= '1' when state = DONE else '0';
  data_o   <= std_logic_vector(cnt(WIDTH - 1 downto 0));

  gen_regs : for i in 0 to 3 generate
    signal r : std_logic;
  begin
    r <= en_i;
  end generate gen_regs;

  u_child : entity work.frame_gen
    generic map (
      WIDTH => 4,
      DEPTH => 2
    )
    port map (
      clk_i    => clk_i,   -- same clock
      rstn_i   => rstn_i,
      en_i     => '0',
      start_i  => '0',
      data_o   => open,
      marker_o => open
    );
end architecture rtl;
